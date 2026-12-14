//! Failures reading, locking, or writing the feedback notice state file.

use std::{io, path::PathBuf};
use thiserror::Error;

/// A failure reading, locking, or writing the feedback notice state file.
///
/// None of these fails a command: a notice that cannot be decided or recorded is simply not shown.
/// Only `cassiopeia feedback` reports them, because there the file is the point of the command. A
/// file that holds no feedback notice state is no failure: it loads as
/// [`StoredState::Damaged`](crate::state_file::StoredState::Damaged).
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

    /// The state could not be turned into JSON.
    #[error("Failed to serialise the feedback notice state")]
    Serialize(#[source] serde_json::Error),

    /// The state file's path names no folder to keep it in.
    #[error("The feedback notice state path '{}' names no folder", path.display())]
    NoFolder {
        /// The state file.
        path: PathBuf,
    },

    /// The lock file beside the state file could not be opened or locked.
    #[error("Failed to lock the feedback notice state with '{}'", path.display())]
    Lock {
        /// Why it could not be opened or locked.
        source: io::Error,
        /// The lock file.
        path: PathBuf,
    },

    /// Another command holds the lock on the state, and the caller would not wait for it.
    #[error("Another command holds the lock on the feedback notice state at '{}'", path.display())]
    Held {
        /// The lock file.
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

#[cfg(test)]
mod tests {
    use crate::error::StateFileError;
    use pretty_assertions::assert_eq;
    use std::{
        error::Error,
        io::{self, ErrorKind},
        path::PathBuf,
    };

    fn denied() -> io::Error {
        io::Error::new(ErrorKind::PermissionDenied, "permission denied")
    }

    /// The message of `error`'s source, which the second line of a reported error shows.
    fn source_message(error: &StateFileError) -> Option<String> {
        error.source().map(ToString::to_string)
    }

    #[test]
    fn a_read_failure_names_the_state_file_and_keeps_its_cause() {
        let error = StateFileError::Read {
            source: denied(),
            path: PathBuf::from("state/feedback-notices.json"),
        };

        assert_eq!(error.to_string(), "Failed to read the feedback notice state at 'state/feedback-notices.json'");
        assert_eq!(source_message(&error).as_deref(), Some("permission denied"));
    }

    #[test]
    fn a_serialisation_failure_keeps_its_cause() {
        let cause = serde_json::from_str::<u8>("x").expect_err("x is no number");
        let cause_message = cause.to_string();
        let error = StateFileError::Serialize(cause);

        assert_eq!(error.to_string(), "Failed to serialise the feedback notice state");
        assert_eq!(source_message(&error), Some(cause_message));
    }

    #[test]
    fn a_path_without_a_folder_is_named() {
        let error = StateFileError::NoFolder { path: PathBuf::from("/") };

        assert_eq!(error.to_string(), "The feedback notice state path '/' names no folder");
        assert!(error.source().is_none());
    }

    #[test]
    fn a_lock_failure_names_the_lock_file_and_keeps_its_cause() {
        let error = StateFileError::Lock {
            source: denied(),
            path: PathBuf::from("state/feedback-notices.lock"),
        };

        assert_eq!(error.to_string(), "Failed to lock the feedback notice state with 'state/feedback-notices.lock'");
        assert_eq!(source_message(&error).as_deref(), Some("permission denied"));
    }

    #[test]
    fn a_lock_held_elsewhere_names_the_lock_file() {
        let error = StateFileError::Held {
            path: PathBuf::from("state/feedback-notices.lock"),
        };

        assert_eq!(
            error.to_string(),
            "Another command holds the lock on the feedback notice state at 'state/feedback-notices.lock'"
        );
        assert!(error.source().is_none());
    }

    #[test]
    fn a_write_failure_names_the_state_file_and_keeps_its_cause() {
        let error = StateFileError::Write {
            source: denied(),
            path: PathBuf::from("state/feedback-notices.json"),
        };

        assert_eq!(error.to_string(), "Failed to write the feedback notice state at 'state/feedback-notices.json'");
        assert_eq!(source_message(&error).as_deref(), Some("permission denied"));
    }
}
