use crate::{read_kind::ReadKind, service_root::ServiceRoot, snapshot::error::SnapshotError, version::StaVersion};
use cassiopeia_json_lines::versioned_format::{FormatKey, FormatVersion, VersionedFormat};
use chrono::{DateTime, Utc};
use getset::{CopyGetters, Getters};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The snapshot format this crate writes and reads: the header's `sensorthingsSnapshot` member names
/// the format, and so tells a snapshot from any other JSON line, and holds the version.
pub const SNAPSHOT_FORMAT: VersionedFormat = VersionedFormat::new(FormatKey::new("sensorthingsSnapshot"), FormatVersion::new(1));

/// A header as a snapshot starts with, quoted where a file lacks one.
pub const EXPECTED_HEADER: &str =
    r#"{"sensorthingsSnapshot":1,"serviceRoot":"https://iot.example.org/v1.1","version":"v1.1","read":"latest","collectedAt":"2026-11-12T10:00:00Z"}"#;

/// Line 1 of a snapshot: where the readings were collected, how, and when.
#[derive(Debug, Clone, PartialEq, Eq, Getters, CopyGetters, Serialize, Deserialize)]
#[serde(try_from = "HeaderLine", into = "HeaderLine")]
pub struct SnapshotHeader {
    /// The service root the readings were read from.
    #[getset(get = "pub")]
    service_root: ServiceRoot,
    /// How the read chose the readings it took.
    #[getset(get_copy = "pub")]
    read: ReadKind,
    /// When the collection cycle started.
    #[getset(get_copy = "pub")]
    collected_at: DateTime<Utc>,
}

/// The header as it is written: the snapshot format and the root's version are stated beside the
/// members they follow from, so a reader of the file sees them without parsing the root.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HeaderLine {
    sensorthings_snapshot: FormatVersion,
    service_root: ServiceRoot,
    version: StaVersion,
    read: ReadKind,
    collected_at: DateTime<Utc>,
}

/// Why a header line that names snapshot format 1 is still no header.
#[derive(Debug, Error)]
enum HeaderLineError {
    /// The header names another snapshot format.
    #[error("snapshot version {0} is not supported")]
    UnsupportedFormat(FormatVersion),
    /// The stated version differs from the one the service root ends with.
    #[error("the header states version {stated}, but its service root serves {served}")]
    VersionMismatch { stated: StaVersion, served: StaVersion },
}

impl SnapshotHeader {
    /// A header for readings read from `service_root` by a `read` read whose cycle started at
    /// `collected_at`.
    #[must_use]
    pub const fn new(service_root: ServiceRoot, read: ReadKind, collected_at: DateTime<Utc>) -> SnapshotHeader {
        SnapshotHeader {
            service_root,
            read,
            collected_at,
        }
    }

    /// Reads the header from the text of a snapshot's first line.
    ///
    /// # Errors
    ///
    /// Returns [`SnapshotError::MissingHeader`] when the line is no JSON object naming a snapshot
    /// format, [`SnapshotError::UnsupportedVersion`] when it names another format than
    /// [`SNAPSHOT_FORMAT`], and [`SnapshotError::Malformed`] when its members are no header's, a
    /// member named twice included.
    pub fn from_line(line: &str) -> Result<SnapshotHeader, SnapshotError> {
        Ok(SNAPSHOT_FORMAT.read_header(line)?)
    }

    /// Whether the text of a first line names the snapshot format: it is a JSON object with the
    /// `sensorthingsSnapshot` member at its top level.
    ///
    /// The line need not be a header Cassiopeia reads, so a file of another version, or with members
    /// that do not read, still names the format, and the ingestor then names what is wrong.
    #[must_use]
    pub fn names_format(line: &str) -> bool {
        SNAPSHOT_FORMAT.names_format(line)
    }
}

// Not derivable: the written line states the snapshot format and the version, which the header
// holds only through the root it was read from.
impl From<SnapshotHeader> for HeaderLine {
    fn from(header: SnapshotHeader) -> HeaderLine {
        HeaderLine {
            sensorthings_snapshot: SNAPSHOT_FORMAT.version(),
            version: header.service_root.version(),
            service_root: header.service_root,
            read: header.read,
            collected_at: header.collected_at,
        }
    }
}

impl TryFrom<HeaderLine> for SnapshotHeader {
    type Error = HeaderLineError;

    fn try_from(line: HeaderLine) -> Result<SnapshotHeader, HeaderLineError> {
        if line.sensorthings_snapshot != SNAPSHOT_FORMAT.version() {
            return Err(HeaderLineError::UnsupportedFormat(line.sensorthings_snapshot));
        }
        if line.version != line.service_root.version() {
            return Err(HeaderLineError::VersionMismatch {
                stated: line.version,
                served: line.service_root.version(),
            });
        }
        Ok(SnapshotHeader::new(line.service_root, line.read, line.collected_at))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        read_kind::ReadKind,
        service_root::ServiceRoot,
        snapshot::{
            error::SnapshotError,
            header::{EXPECTED_HEADER, SnapshotHeader},
        },
    };
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use url::Url;

    fn header(read: ReadKind) -> SnapshotHeader {
        SnapshotHeader::new(
            ServiceRoot::try_from(Url::parse("https://h.example/v1.1").unwrap()).unwrap(),
            read,
            Utc.with_ymd_and_hms(2026, 11, 12, 10, 0, 0).unwrap(),
        )
    }

    #[test]
    fn the_snapshot_header_is_written_exactly() {
        assert_eq!(
            serde_json::to_string(&header(ReadKind::Latest)).unwrap(),
            r#"{"sensorthingsSnapshot":1,"serviceRoot":"https://h.example/v1.1","version":"v1.1","read":"latest","collectedAt":"2026-11-12T10:00:00Z"}"#
        );
    }

    #[test]
    fn a_written_header_is_read_back() {
        let written = serde_json::to_string(&header(ReadKind::Range)).unwrap();

        assert_eq!(SnapshotHeader::from_line(&written).unwrap(), header(ReadKind::Range));
    }

    #[test]
    fn the_expected_header_quoted_in_errors_is_a_header() {
        assert_eq!(SnapshotHeader::from_line(EXPECTED_HEADER).unwrap().read(), ReadKind::Latest);
    }

    #[test]
    fn a_line_without_the_format_key_is_no_header() {
        for line in [r#"{"value":[]}"#, "not json", "[1]", ""] {
            assert!(matches!(SnapshotHeader::from_line(line), Err(SnapshotError::MissingHeader)), "{line}");
        }
    }

    #[test]
    fn a_line_that_names_the_format_only_nested_is_no_header() {
        for line in [r#"{"meta":{"sensorthingsSnapshot":1}}"#, r#"[{"sensorthingsSnapshot":1}]"#] {
            assert!(matches!(SnapshotHeader::from_line(line), Err(SnapshotError::MissingHeader)), "{line}");
            assert!(!SnapshotHeader::names_format(line), "{line}");
        }
    }

    #[test]
    fn a_line_names_the_format_by_its_top_level_member_whatever_its_other_members_are() {
        for line in [
            r#"{"sensorthingsSnapshot":1}"#,
            r#"{"sensorthingsSnapshot":2}"#,
            r#"{"sensorthingsSnapshot":1,"serviceRoot":"https://h.example/v9","token":"x"}"#,
        ] {
            assert!(SnapshotHeader::names_format(line), "{line}");
        }
    }

    #[test]
    fn a_header_that_names_a_member_twice_is_malformed_at_line_one() {
        let line = r#"{"sensorthingsSnapshot":1,"serviceRoot":"https://h.example/v1.1","version":"v1.1","read":"latest","read":"range","collectedAt":"2026-11-12T10:00:00Z"}"#;

        let error = SnapshotHeader::from_line(line).unwrap_err();

        assert!(matches!(&error, SnapshotError::Malformed { line, .. } if line.get() == 1), "{error}");
    }

    #[test]
    fn another_snapshot_format_is_unsupported() {
        let error = SnapshotHeader::from_line(r#"{"sensorthingsSnapshot":2}"#).unwrap_err();

        assert!(matches!(error, SnapshotError::UnsupportedVersion { found } if found == json!(2)));
    }

    #[test]
    fn a_header_read_directly_refuses_another_snapshot_format() {
        let line = r#"{"sensorthingsSnapshot":2,"serviceRoot":"https://h.example/v1.1","version":"v1.1","read":"latest","collectedAt":"2026-11-12T10:00:00Z"}"#;

        let error = serde_json::from_str::<SnapshotHeader>(line).unwrap_err();

        assert!(error.to_string().contains("snapshot version 2 is not supported"), "{error}");
    }

    #[test]
    fn a_header_whose_version_differs_from_its_root_is_malformed() {
        let line = r#"{"sensorthingsSnapshot":1,"serviceRoot":"https://h.example/v1.1","version":"v1.0","read":"latest","collectedAt":"2026-11-12T10:00:00Z"}"#;

        let error = SnapshotHeader::from_line(line).unwrap_err();

        assert!(matches!(error, SnapshotError::Malformed { .. }), "{error}");
    }

    #[test]
    fn a_header_with_an_unknown_member_is_malformed() {
        let line = r#"{"sensorthingsSnapshot":1,"serviceRoot":"https://h.example/v1.1","version":"v1.1","read":"latest","collectedAt":"2026-11-12T10:00:00Z","token":"x"}"#;

        assert!(matches!(SnapshotHeader::from_line(line), Err(SnapshotError::Malformed { .. })));
    }
}
