use std::io;
use thiserror::Error;

/// Why a versioned file cannot be started.
#[derive(Debug, Error)]
pub enum WriteError {
    /// The header line could not be serialized or written.
    #[error("the header line could not be written")]
    Io(#[from] io::Error),

    /// The header line, with its line feed, is longer than a reader that tells a versioned file
    /// from other JSON by its first line looks into the file.
    #[error("the header line is {length} bytes with its line feed, but a header line must end within the first {limit} bytes of the file")]
    HeaderTooLong {
        /// The length of the header line, with its line feed, in bytes.
        length: usize,
        /// The number of bytes at the start of the file the header line must end within.
        limit: usize,
    },
}

#[cfg(test)]
mod tests {
    use crate::write_error::WriteError;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_header_too_long_names_its_length_and_the_limit() {
        let error = WriteError::HeaderTooLong { length: 5000, limit: 4096 };

        assert_eq!(
            error.to_string(),
            "the header line is 5000 bytes with its line feed, but a header line must end within the first 4096 bytes of the file"
        );
    }
}
