use crate::{versioned_format::HEADER_WINDOW, write_error::WriteError};
use serde::Serialize;
use std::io::{self, Write};

/// Writes a line-oriented JSON file: a header line, then one JSON value on each line after it.
///
/// Every line is compact JSON followed by `\n`, and compact JSON holds no line break, so every line
/// holds one value whatever the value holds.
pub struct LineWriter<W> {
    /// Where the file is written.
    target: W,
}

impl<W: Write> LineWriter<W> {
    /// Starts a file in `target` with `header` as its first line.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError::HeaderTooLong`] when the header line, with its line feed, is longer than
    /// [`HEADER_WINDOW`], and [`WriteError::Io`] when `header` cannot be written as JSON or writing
    /// to `target` failed.
    pub fn start(mut target: W, header: &impl Serialize) -> Result<LineWriter<W>, WriteError> {
        let mut line = serde_json::to_vec(header).map_err(io::Error::from)?;
        line.push(b'\n');
        if line.len() > HEADER_WINDOW {
            return Err(WriteError::HeaderTooLong {
                length: line.len(),
                limit: HEADER_WINDOW,
            });
        }
        target.write_all(&line)?;
        Ok(LineWriter { target })
    }

    /// Writes `line` as one JSON value followed by `\n`.
    ///
    /// # Errors
    ///
    /// Returns the [`io::Error`] writing to the target failed with, or the one a value that cannot be
    /// written as JSON failed with.
    pub fn write(&mut self, line: &impl Serialize) -> io::Result<()> {
        serde_json::to_writer(&mut self.target, line)?;
        self.target.write_all(b"\n")
    }

    /// Flushes the target and hands it back.
    ///
    /// # Errors
    ///
    /// Returns the [`io::Error`] flushing the target failed with.
    pub fn finish(mut self) -> io::Result<W> {
        self.target.flush()?;
        Ok(self.target)
    }
}

#[cfg(test)]
mod tests {
    use crate::{line_writer::LineWriter, versioned_format::HEADER_WINDOW, write_error::WriteError};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    /// A header that, with its line feed, is `length` bytes long.
    fn header_of_length(length: usize) -> Value {
        let bare = serde_json::to_string(&json!({"k": 1, "pad": ""})).unwrap().len() + 1;
        json!({"k": 1, "pad": "x".repeat(length - bare)})
    }

    #[test]
    fn a_header_and_the_values_after_it_are_written_compactly_each_ended_by_a_line_feed() {
        let mut writer = LineWriter::start(Vec::new(), &json!({"k": 1})).unwrap();
        writer.write(&json!({"a": [1, 2]})).unwrap();
        writer.write(&json!("x")).unwrap();

        let written = writer.finish().unwrap();

        assert_eq!(String::from_utf8(written).unwrap(), "{\"k\":1}\n{\"a\":[1,2]}\n\"x\"\n");
    }

    #[test]
    fn a_line_feed_inside_a_text_stays_inside_its_line() {
        let mut writer = LineWriter::start(Vec::new(), &json!({"k": 1})).unwrap();
        writer.write(&json!({"note": "one\ntwo"})).unwrap();

        assert_eq!(String::from_utf8(writer.finish().unwrap()).unwrap().lines().count(), 2);
    }

    #[test]
    fn a_header_that_ends_exactly_at_the_end_of_the_window_is_written() {
        let writer = LineWriter::start(Vec::new(), &header_of_length(HEADER_WINDOW)).unwrap();

        assert_eq!(writer.finish().unwrap().len(), HEADER_WINDOW);
    }

    #[test]
    fn a_header_one_byte_past_the_window_is_refused_and_nothing_is_written() {
        let mut target = Vec::new();

        let error = LineWriter::start(&mut target, &header_of_length(HEADER_WINDOW + 1)).err().unwrap();

        assert!(
            matches!(error, WriteError::HeaderTooLong { length, limit } if length == HEADER_WINDOW + 1 && limit == HEADER_WINDOW),
            "{error}"
        );
        assert_eq!(target, Vec::<u8>::new());
    }
}
