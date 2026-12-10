//! Failures reading or writing the feedback notice state file.

use std::{io, path::PathBuf};
use thiserror::Error;

/// A failure reading or writing the feedback notice state file.
///
/// None of these fails a command: a notice that cannot be decided or recorded is simply not shown.
/// Only `cassiopeia feedback` reports them, because there the file is the point of the command.
#[derive(Debug, Error)]
pub enum StateFileError {
    /// The state file exists but could not be read.
    #[error("Failed to read the feedback notice state at '{}'", path.display())]
    Read {
        /// Why it could not be read.
        source: io::Error,
        /// The state file.
        path: PathBuf,
    },

    /// The state file is not a feedback notice state.
    #[error("Failed to parse the feedback notice state at '{}'", path.display())]
    Parse {
        /// Why it could not be parsed.
        source: serde_json::Error,
        /// The state file.
        path: PathBuf,
    },

    /// The state could not be turned into JSON.
    #[error("Failed to serialise the feedback notice state")]
    Serialize(#[source] serde_json::Error),

    /// The state file's path names no folder to keep it in.
    #[error("The feedback notice state path '{}' names no folder", path.display())]
    NoFolder {
        /// The state file.
        path: PathBuf,
    },

    /// The state file, or its folder, could not be written.
    #[error("Failed to write the feedback notice state at '{}'", path.display())]
    Write {
        /// Why it could not be written.
        source: io::Error,
        /// The state file.
        path: PathBuf,
    },
}
