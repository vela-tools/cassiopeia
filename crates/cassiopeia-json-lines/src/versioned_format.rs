use crate::{line_number::LineNumber, read_error::ReadError};
use derive_more::Display;
use serde::{
    Deserialize,
    Deserializer as _,
    Serialize,
    de::{DeserializeOwned, DeserializeSeed, Error, IgnoredAny, MapAccess, Visitor},
};
use serde_json::{Deserializer, Value};
use std::fmt;

/// The number of bytes at the start of a file within which the header line of a versioned file, with
/// its line feed, must end: the longest a header line may be is one byte short of it.
///
/// A header is one short JSON object, so a reader that tells a versioned file from any other JSON by
/// its first line, such as the profiler, looks for the end of that line only this far, and never
/// scans a large JSON document to its end for a line break. A writer refuses a header line that
/// would end past it, so a file it writes is one such a reader recognises.
pub const HEADER_WINDOW: usize = 4 * 1024;

/// The number of a version of a line-oriented file format, as the header's format member holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FormatVersion(u64);

impl FormatVersion {
    /// The version numbered `number`.
    #[must_use]
    pub const fn new(number: u64) -> FormatVersion {
        FormatVersion(number)
    }

    /// The number of the version.
    pub(crate) const fn get(self) -> u64 {
        self.0
    }
}

/// The name of the header member that names a line-oriented file format, and so tells a file of the
/// format from any other JSON line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatKey(&'static str);

impl FormatKey {
    /// The member named `name`.
    #[must_use]
    pub const fn new(name: &'static str) -> FormatKey {
        FormatKey(name)
    }
}

/// A line-oriented file format a reader supports: the header member that names the format, and the
/// version of the format whose files the reader reads.
///
/// A header is a JSON object on the first line of the file that has the member `key`, whose value is
/// the number of the format's version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionedFormat {
    /// The header member that names the format.
    key: FormatKey,
    /// The version of the format a reader supports.
    version: FormatVersion,
}

/// What the top level of a line says about the format's member.
enum FormatMember {
    /// The line has no such member.
    Absent,
    /// The line has the member once, with this value.
    Version(Value),
    /// The line names the member more than once.
    Repeated,
}

impl VersionedFormat {
    /// The format whose header names it by the member `key` and whose supported version is `version`.
    #[must_use]
    pub const fn new(key: FormatKey, version: FormatVersion) -> VersionedFormat {
        VersionedFormat { key, version }
    }

    /// The version of the format a reader supports.
    #[must_use]
    pub const fn version(&self) -> FormatVersion {
        self.version
    }

    /// Reads the text of a file's first line as its header, an `H`.
    ///
    /// The line is read as an `H` from its own text, so a member the line names twice is refused as
    /// `H` refuses it, instead of reading as its last value. The format's own member is refused when
    /// named twice whatever `H` is.
    ///
    /// # Errors
    ///
    /// Returns [`ReadError::NoHeader`] when `line` is no JSON object, or has no member that names the
    /// format at its top level, [`ReadError::UnsupportedVersion`] when that member's value is not
    /// the supported version, and [`ReadError::Malformed`] when the format's member is named twice
    /// or the members are no `H`'s.
    pub fn read_header<H: DeserializeOwned>(&self, line: &str) -> Result<H, ReadError> {
        match self.probe(line) {
            None | Some(FormatMember::Absent) => Err(ReadError::NoHeader),
            Some(FormatMember::Repeated) => Err(ReadError::Malformed {
                line: LineNumber::FIRST,
                source: serde_json::Error::duplicate_field(self.key.0),
            }),
            Some(FormatMember::Version(found)) if found.as_u64() != Some(self.version.get()) => Err(ReadError::UnsupportedVersion { found }),
            Some(FormatMember::Version(_)) => serde_json::from_str(line).map_err(|source| ReadError::Malformed {
                line: LineNumber::FIRST,
                source,
            }),
        }
    }

    /// Whether `line` names the format: it is a JSON object with the format's member at its top
    /// level.
    ///
    /// The line need not be a header a reader reads, so a line of another version, or with members
    /// that do not read, still names the format, and a reader then says what is wrong. Only the
    /// format's member is read, not the other members.
    #[must_use]
    pub fn names_format(&self, line: &str) -> bool {
        matches!(self.probe(line), Some(FormatMember::Version(_) | FormatMember::Repeated))
    }

    /// What the JSON object `line` holds says about the format's member, or `None` when `line` is
    /// no JSON object by itself.
    fn probe(&self, line: &str) -> Option<FormatMember> {
        let mut text = Deserializer::from_str(line);
        let member = text.deserialize_map(MemberProbe { key: self.key }).ok()?;
        text.end().ok()?;
        Some(member)
    }
}

/// Reads a JSON object for the value of one member, and skips the others unread.
struct MemberProbe {
    /// The member looked for.
    key: FormatKey,
}

// Not derivable: the member looked for is known only at run time, and serde's derive cannot skip the
// others.
impl<'de> Visitor<'de> for MemberProbe {
    type Value = FormatMember;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut members: A) -> Result<FormatMember, A::Error> {
        let mut found = FormatMember::Absent;
        while let Some(name) = members.next_key_seed(MemberName { key: self.key })? {
            found = match (name, found) {
                (MemberKind::Other, found) => {
                    members.next_value::<IgnoredAny>()?;
                    found
                }
                (MemberKind::Format, FormatMember::Absent) => FormatMember::Version(members.next_value::<Value>()?),
                (MemberKind::Format, FormatMember::Version(_) | FormatMember::Repeated) => {
                    members.next_value::<IgnoredAny>()?;
                    FormatMember::Repeated
                }
            };
        }
        Ok(found)
    }
}

/// Whether a member's name is the format's.
enum MemberKind {
    /// The name is the format's member.
    Format,
    /// The name is any other.
    Other,
}

/// Reads the name of a member and tells whether it is the format's, without keeping the name.
struct MemberName {
    /// The member looked for.
    key: FormatKey,
}

// Not derivable: a name is compared where it is read, so none is allocated, and an escaped name is
// compared as decoded.
impl Visitor<'_> for MemberName {
    type Value = MemberKind;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the name of a member")
    }

    fn visit_str<E: Error>(self, name: &str) -> Result<MemberKind, E> {
        Ok(if name == self.key.0 { MemberKind::Format } else { MemberKind::Other })
    }
}

// Not derivable: the name is read in place by the visitor.
impl<'de> DeserializeSeed<'de> for MemberName {
    type Value = MemberKind;

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<MemberKind, D::Error> {
        deserializer.deserialize_str(self)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        read_error::ReadError,
        versioned_format::{FormatKey, FormatVersion, VersionedFormat},
    };
    use pretty_assertions::assert_eq;
    use serde::Deserialize;
    use serde_json::json;

    const FORMAT: VersionedFormat = VersionedFormat::new(FormatKey::new("fooSnapshot"), FormatVersion::new(1));

    #[derive(Debug, PartialEq, Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Header {
        foo_snapshot: FormatVersion,
        root: String,
        tenant: Option<String>,
    }

    /// A header that does not name the format, so a format member named twice is refused by the
    /// format and not by the header's own members.
    #[derive(Debug, Deserialize)]
    struct LooseHeader {}

    #[test]
    fn a_line_with_the_format_key_at_the_supported_version_reads_as_the_header() {
        let header = FORMAT
            .read_header::<Header>(r#"{"fooSnapshot":1,"root":"https://h.example","tenant":null}"#)
            .unwrap();

        assert_eq!(
            header,
            Header {
                foo_snapshot: FormatVersion::new(1),
                root: "https://h.example".to_owned(),
                tenant: None,
            }
        );
    }

    #[test]
    fn a_line_that_is_no_object_or_lacks_the_key_is_no_header() {
        for line in ["not json", "", "[1]", "5", r#"{"entity":{}}"#, r#"{"otherSnapshot":1}"#, r#"{"fooSnapshot":1"#] {
            assert!(matches!(FORMAT.read_header::<Header>(line), Err(ReadError::NoHeader)), "{line}");
            assert!(!FORMAT.names_format(line), "{line}");
        }
    }

    #[test]
    fn a_line_with_the_format_key_only_nested_is_no_header() {
        for line in [r#"{"meta":{"fooSnapshot":1}}"#, r#"[{"fooSnapshot":1}]"#, r#"{"meta":[{"fooSnapshot":1}]}"#] {
            assert!(matches!(FORMAT.read_header::<Header>(line), Err(ReadError::NoHeader)), "{line}");
            assert!(!FORMAT.names_format(line), "{line}");
        }
    }

    #[test]
    fn a_line_with_text_after_the_object_is_no_header() {
        for line in [r#"{"fooSnapshot":1} x"#, r#"{"fooSnapshot":1}{"fooSnapshot":1}"#] {
            assert!(matches!(FORMAT.read_header::<Header>(line), Err(ReadError::NoHeader)), "{line}");
            assert!(!FORMAT.names_format(line), "{line}");
        }
    }

    #[test]
    fn a_line_naming_another_version_is_refused_with_the_value_found() {
        for (line, found) in [
            (r#"{"fooSnapshot":2}"#, json!(2)),
            (r#"{"fooSnapshot":"1"}"#, json!("1")),
            (r#"{"fooSnapshot":null}"#, json!(null)),
        ] {
            assert!(
                matches!(FORMAT.read_header::<Header>(line), Err(ReadError::UnsupportedVersion { found: value }) if value == found),
                "{line}"
            );
            assert!(FORMAT.names_format(line), "{line}");
        }
    }

    #[test]
    fn a_version_written_as_a_fraction_or_with_an_exponent_is_unsupported() {
        for (line, found) in [(r#"{"fooSnapshot":1.0}"#, json!(1.0)), (r#"{"fooSnapshot":1e0}"#, json!(1e0))] {
            assert!(
                matches!(FORMAT.read_header::<Header>(line), Err(ReadError::UnsupportedVersion { found: value }) if value == found),
                "{line}"
            );
            assert!(FORMAT.names_format(line), "{line}");
        }
    }

    #[test]
    fn a_line_whose_members_do_not_read_still_names_the_format() {
        let line = r#"{"fooSnapshot":1,"token":"x"}"#;

        assert!(matches!(FORMAT.read_header::<Header>(line), Err(ReadError::Malformed { .. })));
        assert!(FORMAT.names_format(line));
    }

    #[test]
    fn a_header_that_names_a_member_twice_is_malformed_instead_of_reading_as_its_last_value() {
        let line = r#"{"fooSnapshot":1,"root":"r","tenant":"a","tenant":"b"}"#;

        let error = FORMAT.read_header::<Header>(line).unwrap_err();

        assert!(
            matches!(&error, ReadError::Malformed { source, .. } if source.to_string().contains("duplicate field `tenant`")),
            "{error}"
        );
    }

    #[test]
    fn a_format_member_named_twice_is_malformed_whichever_value_comes_first() {
        for line in [
            r#"{"fooSnapshot":1,"fooSnapshot":2,"root":"r"}"#,
            r#"{"fooSnapshot":2,"fooSnapshot":1,"root":"r"}"#,
            r#"{"fooSnapshot":1,"root":"r","fooSnapshot":1}"#,
        ] {
            let error = FORMAT.read_header::<LooseHeader>(line).unwrap_err();

            assert!(
                matches!(&error, ReadError::Malformed { line, source } if line.get() == 1 && source.to_string().contains("duplicate field `fooSnapshot`")),
                "{line}: {error}"
            );
            assert!(FORMAT.names_format(line), "{line}");
        }
    }

    #[test]
    fn a_format_member_written_with_an_escape_is_still_the_format_member() {
        let line = r#"{"fooSnapshot":1,"root":"r","tenant":null}"#;

        assert_eq!(FORMAT.read_header::<Header>(line).unwrap().root, "r");
        assert!(FORMAT.names_format(line));
    }

    #[test]
    fn a_byte_order_mark_before_the_header_gives_no_header() {
        let line = "\u{feff}{\"fooSnapshot\":1}";

        assert!(matches!(FORMAT.read_header::<Header>(line), Err(ReadError::NoHeader)));
    }

    #[test]
    fn the_format_names_its_version() {
        assert_eq!(FORMAT.version().get(), 1);
        assert_eq!(FORMAT.version().to_string(), "1");
    }
}
