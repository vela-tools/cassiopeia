//! The reading and writing of a line-oriented JSON file, such as a snapshot.
//!
//! A snapshot file is read line by line, and what cannot be read, or what reading a line lost, is
//! named by the line it was found on. Every snapshot format numbers its lines the same way, starts
//! with a header line that names its format and version, holds one JSON value on each line after it,
//! and ends each line with a line feed, so the numbering, the recognition and reading of the header,
//! the line-by-line reading and the writing of a line live here, apart from any one format.

pub mod line_number;
pub mod line_reader;
pub mod line_writer;
pub mod read_error;
pub mod versioned_file;
pub mod versioned_format;
pub mod write_error;
