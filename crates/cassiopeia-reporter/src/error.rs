//! Error types for the reporter library.

use indicatif::style::TemplateError;
use std::{io, path::PathBuf, result};
use thiserror::Error;
use tracing_appender::rolling::InitError;

/// Failures raised while building or installing the global reporter.
#[derive(Debug, Error)]
pub enum ReporterError {
    /// The global reporter was already installed by an earlier call.
    #[error("Logger already initialized")]
    AlreadyInitialized,

    /// A reporter template could not be parsed into an indicatif progress style.
    #[error("A progress style template is malformed")]
    InvalidStyleTemplate(#[source] TemplateError),
}

/// Why the log file could not be opened.
///
/// None of these stops a command: it runs without a log file and warns once that it does.
#[derive(Debug, Error)]
pub enum LogFileError {
    /// The file sink's folder is missing and cannot be created.
    #[error("Log folder `{}` cannot be created", folder.display())]
    FolderUncreatable {
        /// The folder the file sink writes into.
        folder: PathBuf,
        /// What creating the folder reported.
        #[source]
        source: io::Error,
    },

    /// The file sink's folder exists, but the log file cannot be created or opened in it.
    #[error("Log folder `{}` cannot be written to", folder.display())]
    FolderUnwritable {
        /// The folder the file sink writes into.
        folder: PathBuf,
        /// What opening the log file reported.
        #[source]
        source: InitError,
    },

    /// The file sink's file name is not UTF-8, which the rotating appender needs to name each day's
    /// file.
    #[error("Log file name `{}` is not valid UTF-8", file_name.display())]
    FileName {
        /// The configured file name.
        file_name: PathBuf,
    },
}

/// The result type every fallible reporter operation returns.
pub type Result<T> = result::Result<T, ReporterError>;

#[cfg(test)]
mod tests {
    use crate::error::{LogFileError, ReporterError};
    use indicatif::ProgressStyle;
    use pretty_assertions::assert_eq;
    use std::{error::Error, io, path::PathBuf};

    #[test]
    fn an_installed_reporter_renders_its_own_message() {
        assert!(ReporterError::AlreadyInitialized.to_string().contains("already initialized"));
    }

    #[test]
    fn a_malformed_template_keeps_the_parser_failure_as_its_cause() {
        let Err(failure) = ProgressStyle::with_template("{msg:*}") else {
            panic!("the template must be rejected");
        };
        let error = ReporterError::InvalidStyleTemplate(failure);

        assert!(error.source().is_some());
    }

    #[test]
    fn a_log_folder_that_cannot_be_created_names_the_folder_and_keeps_the_failure_as_its_cause() {
        let error = LogFileError::FolderUncreatable {
            folder: PathBuf::from("/var/log/cassiopeia/logs"),
            source: io::Error::from(io::ErrorKind::PermissionDenied),
        };

        assert_eq!(error.to_string(), "Log folder `/var/log/cassiopeia/logs` cannot be created");
        assert!(error.source().is_some());
    }

    #[test]
    fn a_log_file_name_that_is_not_utf8_names_the_file() {
        let error = LogFileError::FileName {
            file_name: PathBuf::from("cassiopeia.log"),
        };

        assert_eq!(error.to_string(), "Log file name `cassiopeia.log` is not valid UTF-8");
    }
}
