use crate::{line_number::LineNumber, line_reader::LineReader, read_error::ReadError, versioned_format::VersionedFormat};
use serde::de::DeserializeOwned;
use std::io::BufRead;

/// Opens the file `source` holds as a file of `format`: reads its header, and returns it with a
/// reader of the lines after it, each read as a `T`.
///
/// The header is the first line, read as an `H`. A header that names a member twice is refused, as
/// the `H` does not read it.
///
/// # Errors
///
/// Returns [`ReadError::NoHeader`] for a file without a line or one whose first line is no header
/// of `format`, [`ReadError::UnsupportedVersion`] and [`ReadError::Malformed`] for a header of
/// `format` that is not one a reader reads, and [`ReadError::Read`] when the first line cannot be
/// read.
pub fn open<H: DeserializeOwned, R: BufRead, T: DeserializeOwned>(source: R, format: &VersionedFormat) -> Result<(H, LineReader<R, T>), ReadError> {
    let opened = LineReader::open(source).map_err(|source| ReadError::Read {
        line: LineNumber::FIRST,
        source,
    })?;
    let first = opened.ok_or(ReadError::NoHeader)?;
    let header = format.read_header(&first.first_line)?;
    Ok((header, first.lines))
}

#[cfg(test)]
mod tests {
    use crate::{
        read_error::ReadError,
        versioned_file::open,
        versioned_format::{FormatKey, FormatVersion, VersionedFormat},
    };
    use pretty_assertions::assert_eq;
    use serde::Deserialize;
    use serde_json::{Value, json};
    use std::io::Cursor;

    const FORMAT: VersionedFormat = VersionedFormat::new(FormatKey::new("fooSnapshot"), FormatVersion::new(1));

    #[derive(Debug, PartialEq, Deserialize)]
    struct Header {
        root: String,
    }

    fn opened(text: &[u8]) -> Result<(Header, Vec<Value>), ReadError> {
        let (header, lines) = open::<Header, _, Value>(Cursor::new(text), &FORMAT)?;
        let lines = lines.map(|line| line.map(|(_, value)| value)).collect::<Result<Vec<_>, _>>().unwrap();
        Ok((header, lines))
    }

    #[test]
    fn the_header_and_the_lines_after_it_are_read() {
        let (header, lines) = opened(b"{\"fooSnapshot\":1,\"root\":\"r\"}\n{\"a\":1}\n[2]\n").unwrap();

        assert_eq!(header.root, "r");
        assert_eq!(lines, [json!({"a": 1}), json!([2])]);
    }

    #[test]
    fn a_file_without_a_line_has_no_header() {
        assert!(matches!(opened(b""), Err(ReadError::NoHeader)));
    }

    #[test]
    fn a_first_line_that_does_not_name_the_format_is_no_header() {
        assert!(matches!(opened(b"{\"a\":1}\n"), Err(ReadError::NoHeader)));
    }

    #[test]
    fn a_first_line_naming_another_version_is_refused_with_the_value_found() {
        assert!(matches!(opened(b"{\"fooSnapshot\":2}\n"), Err(ReadError::UnsupportedVersion { found }) if found == json!(2)));
    }

    #[test]
    fn a_header_whose_members_do_not_read_is_malformed() {
        assert!(matches!(opened(b"{\"fooSnapshot\":1}\n"), Err(ReadError::Malformed { .. })));
    }

    #[test]
    fn a_header_that_names_a_member_twice_is_malformed() {
        assert!(matches!(
            opened(b"{\"fooSnapshot\":1,\"root\":\"a\",\"root\":\"b\"}\n"),
            Err(ReadError::Malformed { .. })
        ));
    }

    #[test]
    fn a_first_line_that_is_not_utf8_is_a_read_failure_at_line_one() {
        assert!(matches!(opened(b"{\"fooSnapshot\":1,\"root\":\"\xff\"}\n"), Err(ReadError::Read { line, .. }) if line.get() == 1));
    }
}
