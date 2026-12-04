use crate::line_number::LineNumber;
use serde_json::Value;
use std::io;
use thiserror::Error;

/// Why a versioned file, its header or one of its lines cannot be read as the format a reader
/// supports.
#[derive(Debug, Error)]
pub enum ReadError {
    /// The file holds no line, or its first line is no JSON object with the member that names the
    /// format.
    #[error("the first line is no JSON object with a format member")]
    NoHeader,

    /// The first line names the format, but not the version the reader supports.
    #[error("the header names format version {found}")]
    UnsupportedVersion {
        /// The value of the format member.
        found: Value,
    },

    /// A line is no JSON value of the kind the reader reads: the first line, where it names the
    /// supported version but its members are no header's, or a line after it.
    #[error("line {line} is no JSON value of the kind expected")]
    Malformed {
        /// The line's number.
        line: LineNumber,
        /// Why the line did not read as its kind.
        #[source]
        source: serde_json::Error,
    },

    /// The text of a line could not be read, or is not UTF-8.
    #[error("line {line} could not be read")]
    Read {
        /// The line's number.
        line: LineNumber,
        /// Why the text could not be read.
        #[source]
        source: io::Error,
    },
}

#[cfg(test)]
mod tests {
    use crate::{line_number::LineNumber, read_error::ReadError};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::io;

    #[test]
    fn an_unsupported_version_names_the_value_found() {
        let error = ReadError::UnsupportedVersion { found: json!("2") };

        assert_eq!(error.to_string(), r#"the header names format version "2""#);
    }

    #[test]
    fn a_read_failure_names_its_line() {
        let error = ReadError::Read {
            line: LineNumber::FIRST,
            source: io::Error::from(io::ErrorKind::InvalidData),
        };

        assert_eq!(error.to_string(), "line 1 could not be read");
    }

    #[test]
    fn a_malformed_line_names_its_line() {
        let error = ReadError::Malformed {
            line: LineNumber::FIRST.next(),
            source: serde_json::from_str::<u8>("x").unwrap_err(),
        };

        assert_eq!(error.to_string(), "line 2 is no JSON value of the kind expected");
    }
}
