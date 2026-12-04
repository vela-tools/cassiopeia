use crate::snapshot::header::{EXPECTED_HEADER, SNAPSHOT_FORMAT};
use cassiopeia_json_lines::{line_number::LineNumber, read_error::ReadError};
use serde_json::Value;
use std::io;
use thiserror::Error;

/// Why a snapshot file cannot be read.
#[derive(Debug, Error)]
pub enum SnapshotError {
    /// The first line is no snapshot header.
    #[error("the file has no NGSI-v2 snapshot header: its first line must be one, such as {expected}", expected = EXPECTED_HEADER)]
    MissingHeader,

    /// The header names a snapshot format other than the one Cassiopeia writes.
    #[error("snapshot version {found} is not supported: Cassiopeia reads snapshot version {supported}", supported = SNAPSHOT_FORMAT.version())]
    UnsupportedVersion {
        /// The `ngsiV2Snapshot` value the header holds.
        found: Value,
    },

    /// A line is no header, where it is the first, or no entity line, where it follows the header.
    #[error(
        "line {line} of the snapshot cannot be read: line 1 is a header, and every further line is a JSON object with one member, `entity`, that is an object that names each of its members once"
    )]
    Malformed {
        /// The line's number.
        line: LineNumber,
        /// Why the line could not be read.
        #[source]
        source: serde_json::Error,
    },

    /// A line could not be read, or holds text that is not UTF-8.
    #[error("line {line} of the snapshot could not be read")]
    Read {
        /// The line's number.
        line: LineNumber,
        /// Why the text could not be read.
        #[source]
        source: io::Error,
    },
}

// Not derivable: the shared error names the version it found, this error names the format it
// supports, a missing header quotes a header of this format, and a line that is not read is a line that is no entity line.
impl From<ReadError> for SnapshotError {
    fn from(error: ReadError) -> SnapshotError {
        match error {
            ReadError::NoHeader => SnapshotError::MissingHeader,
            ReadError::UnsupportedVersion { found } => SnapshotError::UnsupportedVersion { found },
            ReadError::Malformed { line, source } => SnapshotError::Malformed { line, source },
            ReadError::Read { line, source } => SnapshotError::Read { line, source },
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::snapshot::error::SnapshotError;
    use cassiopeia_json_lines::line_number::LineNumber;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::io;

    #[test]
    fn a_missing_header_quotes_a_header() {
        assert!(SnapshotError::MissingHeader.to_string().contains(r#"{"ngsiV2Snapshot":1,"apiRoot":"#));
    }

    #[test]
    fn an_unsupported_version_names_it() {
        let error = SnapshotError::UnsupportedVersion { found: json!(2) };

        assert_eq!(error.to_string(), "snapshot version 2 is not supported: Cassiopeia reads snapshot version 1");
    }

    #[test]
    fn a_malformed_line_names_its_number_and_the_rule() {
        let error = SnapshotError::Malformed {
            line: LineNumber::FIRST.next().next(),
            source: serde_json::from_str::<u8>("x").unwrap_err(),
        };

        assert!(
            error.to_string().starts_with("line 3 of the snapshot cannot be read: line 1 is a header"),
            "{error}"
        );
        assert!(error.to_string().ends_with("an object that names each of its members once"), "{error}");
    }

    #[test]
    fn a_line_that_could_not_be_read_names_its_number() {
        let error = SnapshotError::Read {
            line: LineNumber::FIRST.next().next().next(),
            source: io::Error::from(io::ErrorKind::InvalidData),
        };

        assert_eq!(error.to_string(), "line 4 of the snapshot could not be read");
    }
}
