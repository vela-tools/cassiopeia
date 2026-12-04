use crate::snapshot::{
    header::{EXPECTED_HEADER, SNAPSHOT_FORMAT},
    line::LineKind,
};
use cassiopeia_json_lines::{line_number::LineNumber, read_error::ReadError};
use serde_json::Value;
use std::io;
use thiserror::Error;

/// Why a snapshot file cannot be read.
#[derive(Debug, Error)]
pub enum SnapshotError {
    /// The first line is no snapshot header.
    #[error("the file has no SensorThings snapshot header: its first line must be one, such as {expected}", expected = EXPECTED_HEADER)]
    MissingHeader,

    /// The header names a snapshot format other than the one Cassiopeia writes.
    #[error("snapshot version {found} is not supported: Cassiopeia reads snapshot version {supported}", supported = SNAPSHOT_FORMAT.version())]
    UnsupportedVersion {
        /// The `sensorthingsSnapshot` value the header holds.
        found: Value,
    },

    /// A line is no JSON object of a kind the snapshot holds.
    #[error("line {line} of the snapshot is no header, data stream, thing, observation or historicalLocation line")]
    Malformed {
        /// The line's number.
        line: LineNumber,
        /// Why the line could not be read as its kind.
        #[source]
        source: serde_json::Error,
    },

    /// A line follows a line of a kind that comes after its own: a data stream line follows a thing
    /// line, an observation line or a historicalLocation line, a thing line follows an observation
    /// line or a historicalLocation line, or an observation line follows a historicalLocation line.
    #[error(
        "line {line} of the snapshot is {kind} line after {after} line, but every data stream line comes first, then every thing line, then every observation line, then every historicalLocation line"
    )]
    OrderViolation {
        /// The line's number.
        line: LineNumber,
        /// The line's kind.
        kind: LineKind,
        /// The kind of the line before it, which comes after its own.
        after: LineKind,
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
// supports, a missing header quotes a header of this format, and a line that is not read is a line that is no line of a kind the snapshot holds.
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
    use crate::snapshot::{error::SnapshotError, line::LineKind};
    use cassiopeia_json_lines::line_number::LineNumber;
    use serde_json::json;
    use std::io;

    #[test]
    fn a_missing_header_names_the_header_expected() {
        assert!(SnapshotError::MissingHeader.to_string().contains(r#"{"sensorthingsSnapshot":1,"serviceRoot":"#));
    }

    #[test]
    fn an_unsupported_version_names_it() {
        let error = SnapshotError::UnsupportedVersion { found: json!(2) };

        assert_eq!(error.to_string(), "snapshot version 2 is not supported: Cassiopeia reads snapshot version 1");
    }

    #[test]
    fn a_line_that_could_not_be_read_names_its_number() {
        let error = SnapshotError::Read {
            line: LineNumber::FIRST.next().next().next(),
            source: io::Error::from(io::ErrorKind::InvalidData),
        };

        assert_eq!(error.to_string(), "line 4 of the snapshot could not be read");
    }

    #[test]
    fn a_data_stream_line_after_a_thing_line_names_both_kinds() {
        let error = SnapshotError::OrderViolation {
            line: LineNumber::FIRST.next().next(),
            kind: LineKind::Datastream,
            after: LineKind::Thing,
        };

        assert!(
            error.to_string().starts_with("line 3 of the snapshot is a data stream line after a thing line"),
            "{error}"
        );
    }

    #[test]
    fn an_order_violation_names_its_line() {
        let error = SnapshotError::OrderViolation {
            line: LineNumber::FIRST.next().next().next().next(),
            kind: LineKind::Datastream,
            after: LineKind::HistoricalLocation,
        };

        assert!(
            error
                .to_string()
                .starts_with("line 5 of the snapshot is a data stream line after a historicalLocation line"),
            "{error}"
        );
    }
}
