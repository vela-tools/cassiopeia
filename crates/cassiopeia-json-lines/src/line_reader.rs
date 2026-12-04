use crate::{line_number::LineNumber, read_error::ReadError};
use serde::de::DeserializeOwned;
use std::{io, io::BufRead, marker::PhantomData};

/// Whether a reader may read on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReaderState {
    /// Lines may follow.
    Reading,
    /// Past the last line, or past a line that could not be read.
    Ended,
}

/// Reads the lines of a line-oriented JSON file one by one, each as a `T`, so a file of any size is
/// read in the memory of one line.
///
/// The reader yields every line after the first, in file order, each with its number, and stops
/// after the first line it cannot read. A line must hold one JSON value: a blank line is refused as
/// a line that is no value, and a line break of either kind (`\n` or `\r\n`) ends a line.
pub struct LineReader<R, T> {
    /// The file's text.
    source: R,
    /// The number of the line read last.
    line: LineNumber,
    /// Whether the reader may read on.
    state: ReaderState,
    /// The text of the line being read, kept so each line reuses one buffer.
    text: String,
    /// The kind each line is read as.
    kind: PhantomData<fn() -> T>,
}

/// The first line of a file, as text, with a reader of the lines after it.
pub(crate) struct OpenedLines<R, T> {
    /// The text of the first line, which the caller reads as its header.
    pub(crate) first_line: String,
    /// The lines after the first.
    pub(crate) lines: LineReader<R, T>,
}

impl<R: BufRead, T: DeserializeOwned> LineReader<R, T> {
    /// Reads the first line of `source` and returns its text with a reader of the lines that follow
    /// it, or `None` when `source` holds no line.
    ///
    /// # Errors
    ///
    /// Returns the [`io::Error`] reading line 1 failed with, which includes text that is not UTF-8.
    pub(crate) fn open(mut source: R) -> io::Result<Option<OpenedLines<R, T>>> {
        let mut first = String::new();
        let read = source.read_line(&mut first)?;
        if read == 0 {
            return Ok(None);
        }
        let reader = LineReader {
            source,
            line: LineNumber::FIRST,
            state: ReaderState::Reading,
            text: String::new(),
            kind: PhantomData,
        };
        Ok(Some(OpenedLines {
            first_line: first,
            lines: reader,
        }))
    }

    /// The number of the line read last, or 1 before any line after the first is read.
    ///
    /// A line that is read but is no value of the kind counts as read, so after a
    /// [`ReadError::Malformed`] the number is that line's. A line whose text cannot be read does not, so
    /// after a [`ReadError::Read`] the number stays at the last line that was read.
    #[must_use]
    pub const fn line(&self) -> LineNumber {
        self.line
    }

    /// Reads the next line, or `None` past the last one.
    fn read_line(&mut self) -> Result<Option<(LineNumber, T)>, ReadError> {
        let line = self.line.next();
        self.text.clear();
        let read = self.source.read_line(&mut self.text).map_err(|source| ReadError::Read { line, source })?;
        if read == 0 {
            return Ok(None);
        }
        self.line = line;
        let value = serde_json::from_str::<T>(&self.text).map_err(|source| ReadError::Malformed { line, source })?;
        Ok(Some((line, value)))
    }
}

impl<R: BufRead, T: DeserializeOwned> Iterator for LineReader<R, T> {
    type Item = Result<(LineNumber, T), ReadError>;

    fn next(&mut self) -> Option<Result<(LineNumber, T), ReadError>> {
        match self.state {
            ReaderState::Ended => None,
            ReaderState::Reading => {
                let read = self.read_line();
                if !matches!(read, Ok(Some(_))) {
                    self.state = ReaderState::Ended;
                }
                read.transpose()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        line_reader::{LineReader, OpenedLines},
        read_error::ReadError,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::io::Cursor;

    fn open(bytes: &[u8]) -> Option<OpenedLines<Cursor<&[u8]>, Value>> {
        LineReader::open(Cursor::new(bytes)).unwrap()
    }

    #[test]
    fn a_source_without_a_line_has_no_first_line() {
        assert!(open(b"").is_none());
    }

    #[test]
    fn the_first_line_is_given_as_text_and_the_lines_after_it_are_numbered_from_two() {
        let OpenedLines {
            first_line: first,
            lines: reader,
        } = open(b"{\"header\":1}\n{\"a\":1}\n[2]\n").unwrap();

        let lines = reader.collect::<Result<Vec<_>, _>>().unwrap();

        assert_eq!(first, "{\"header\":1}\n");
        assert_eq!(lines.iter().map(|(line, _)| line.get()).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(lines.into_iter().map(|(_, value)| value).collect::<Vec<_>>(), [json!({"a": 1}), json!([2])]);
    }

    #[test]
    fn a_first_line_alone_has_no_lines_after_it() {
        let OpenedLines { lines: reader, .. } = open(b"header\n").unwrap();

        assert_eq!(reader.count(), 0);
    }

    #[test]
    fn reading_stops_after_the_first_line_it_cannot_parse() {
        let OpenedLines { lines: mut reader, .. } = open(b"header\nnot json\n{\"a\":1}\n").unwrap();

        assert!(matches!(reader.next(), Some(Err(ReadError::Malformed { line, .. })) if line.get() == 2));
        assert!(reader.next().is_none());
    }

    #[test]
    fn a_line_that_is_not_utf8_is_a_read_failure_that_names_its_line() {
        let OpenedLines { lines: mut reader, .. } = open(b"header\n{\"a\":1}\n{\"b\":\"\xff\"}\n{\"c\":3}\n").unwrap();

        assert!(matches!(reader.next(), Some(Ok((line, _))) if line.get() == 2));
        let error = reader.next().unwrap().unwrap_err();
        assert!(matches!(&error, ReadError::Read { line, .. } if line.get() == 3), "{error}");
        assert_eq!(error.to_string(), "line 3 could not be read");
        assert!(reader.next().is_none());
    }

    #[test]
    fn a_line_ended_by_a_carriage_return_and_a_line_feed_is_read() {
        let OpenedLines { lines: reader, .. } = open(b"header\r\n{\"a\":1}\r\n{\"b\":2}\r\n").unwrap();

        assert_eq!(reader.count(), 2);
    }

    #[test]
    fn a_blank_line_is_refused_as_no_value() {
        let OpenedLines { lines: mut reader, .. } = open(b"header\n\n{\"a\":1}\n").unwrap();

        assert!(matches!(reader.next(), Some(Err(ReadError::Malformed { line, .. })) if line.get() == 2));
    }

    #[test]
    fn a_last_line_without_a_line_break_is_read() {
        let OpenedLines { lines: reader, .. } = open(b"header\n{\"a\":1}").unwrap();

        let lines = reader.collect::<Result<Vec<_>, _>>().unwrap();

        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn the_reader_names_the_line_it_read_last() {
        let OpenedLines { lines: mut reader, .. } = open(b"header\n{\"a\":1}\n").unwrap();
        assert_eq!(reader.line().get(), 1);

        reader.next().unwrap().unwrap();

        assert_eq!(reader.line().get(), 2);
    }

    #[test]
    fn the_reader_stays_at_the_last_line_it_read_after_a_read_failure() {
        let OpenedLines { lines: mut reader, .. } = open(b"header\n{\"a\":1}\n{\"b\":\"\xff\"}\n").unwrap();
        reader.next().unwrap().unwrap();

        assert!(matches!(reader.next(), Some(Err(ReadError::Read { line, .. })) if line.get() == 3));

        assert_eq!(reader.line().get(), 2);
    }

    #[test]
    fn the_reader_names_the_line_that_is_no_value_after_a_parse_failure() {
        let OpenedLines { lines: mut reader, .. } = open(b"header\n{\"a\":1}\nnot json\n").unwrap();
        reader.next().unwrap().unwrap();

        assert!(matches!(reader.next(), Some(Err(ReadError::Malformed { line, .. })) if line.get() == 3));

        assert_eq!(reader.line().get(), 3);
    }

    #[test]
    fn a_first_line_that_is_not_utf8_is_a_read_failure() {
        assert!(LineReader::<_, Value>::open(Cursor::new(&b"\xff\n"[..])).is_err());
    }
}
