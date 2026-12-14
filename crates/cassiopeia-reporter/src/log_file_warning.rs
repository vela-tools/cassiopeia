//! The warning that a command runs without its log file.

use crate::error::LogFileError;
use cassiopeia_diagnostic::{
    cause::causes_of,
    code::{diagnostic_code::DiagnosticCode, run_code::RunCode},
    diagnostic::Diagnostic,
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};

/// What to change so the command writes its log file, or stops warning that it does not.
const fn remedy(error: &LogFileError) -> &'static str {
    match error {
        LogFileError::FolderUnwritable { .. } => {
            "Point `CASSIOPEIA_LOGGER__FILE__DIRECTORY` at a writable folder, or turn the log file off with `CASSIOPEIA_LOGGER__FILE__ENABLED=false`"
        }
        LogFileError::FileName { .. } => {
            "Give `CASSIOPEIA_LOGGER__FILE__FILE_NAME` a UTF-8 name, or turn the log file off with `CASSIOPEIA_LOGGER__FILE__ENABLED=false`"
        }
    }
}

/// The warning that the log file could not be opened, so the command runs without one.
///
/// The headline names what could not be opened, the causes say why, and the last cause says how to
/// fix it or turn the log file off, which a read-only container that keeps no logs needs to stop
/// the warning.
pub(crate) fn log_file_warning(error: &LogFileError) -> Diagnostic {
    DiagnosticBuilder::new(
        Severity::Warning,
        DiagnosticCode::Run(RunCode::LogUnwritable),
        format!("{error}, so this command writes no log file"),
    )
    .with_causes(causes_of(error))
    .with_cause(remedy(error))
    .build()
}

#[cfg(test)]
mod tests {
    use crate::{error::LogFileError, log_file_warning::log_file_warning};
    use cassiopeia_diagnostic::{
        cause::Cause,
        code::{diagnostic_code::DiagnosticCode, run_code::RunCode},
        severity::Severity,
    };
    use pretty_assertions::assert_eq;
    use std::path::PathBuf;
    use tempfile::NamedTempFile;
    use tracing_appender::rolling::RollingFileAppender;

    /// The failure of a log folder inside a regular file, which can be neither created nor written.
    fn unwritable_folder() -> LogFileError {
        let file = NamedTempFile::new().unwrap();
        let folder = file.path().join("logs");
        let Err(source) = RollingFileAppender::builder().build(&folder) else {
            panic!("a folder inside a file cannot hold a log file");
        };
        LogFileError::FolderUnwritable { folder, source }
    }

    #[test]
    fn the_warning_names_the_folder_and_says_the_command_carries_on_without_a_log_file() {
        let error = unwritable_folder();
        let LogFileError::FolderUnwritable { folder, .. } = &error else {
            panic!("the failure is of the folder");
        };

        let warning = log_file_warning(&error);

        assert_eq!(warning.severity(), Severity::Warning);
        assert_eq!(warning.code(), DiagnosticCode::Run(RunCode::LogUnwritable));
        assert_eq!(
            warning.headline(),
            format!("Log folder `{}` cannot be written to, so this command writes no log file", folder.display())
        );
    }

    #[test]
    fn the_warning_gives_the_failure_and_then_how_to_fix_or_silence_it() {
        let warning = log_file_warning(&unwritable_folder());

        let causes: Vec<&str> = warning.causes().iter().map(Cause::as_str).collect();
        assert_eq!(causes.len(), 3, "{causes:?}");
        assert!(causes[0].starts_with("failed to create log directory"), "{causes:?}");
        assert!(causes[2].contains("CASSIOPEIA_LOGGER__FILE__DIRECTORY"), "{causes:?}");
        assert!(causes[2].contains("CASSIOPEIA_LOGGER__FILE__ENABLED=false"), "{causes:?}");
    }

    #[test]
    fn a_file_name_that_is_not_utf8_points_at_the_file_name_setting() {
        let warning = log_file_warning(&LogFileError::FileName {
            file_name: PathBuf::from("cassiopeia.log"),
        });

        let causes: Vec<&str> = warning.causes().iter().map(Cause::as_str).collect();
        assert_eq!(causes.len(), 1, "{causes:?}");
        assert!(causes[0].contains("CASSIOPEIA_LOGGER__FILE__FILE_NAME"), "{causes:?}");
    }
}
