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
        LogFileError::FolderUncreatable { .. } | LogFileError::FolderUnwritable { .. } => {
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
    use std::{io, path::PathBuf};

    fn uncreatable_folder() -> LogFileError {
        LogFileError::FolderUncreatable {
            folder: PathBuf::from("/var/log/cassiopeia/logs"),
            source: io::Error::from(io::ErrorKind::PermissionDenied),
        }
    }

    #[test]
    fn the_warning_names_the_folder_and_says_the_command_carries_on_without_a_log_file() {
        let warning = log_file_warning(&uncreatable_folder());

        assert_eq!(warning.severity(), Severity::Warning);
        assert_eq!(warning.code(), DiagnosticCode::Run(RunCode::LogUnwritable));
        assert_eq!(
            warning.headline(),
            "Log folder `/var/log/cassiopeia/logs` cannot be created, so this command writes no log file"
        );
    }

    #[test]
    fn the_warning_gives_the_failure_and_then_how_to_fix_or_silence_it() {
        let warning = log_file_warning(&uncreatable_folder());

        let causes: Vec<&str> = warning.causes().iter().map(Cause::as_str).collect();
        assert_eq!(causes.len(), 2, "{causes:?}");
        assert_eq!(causes[0], io::Error::from(io::ErrorKind::PermissionDenied).to_string());
        assert!(causes[1].contains("CASSIOPEIA_LOGGER__FILE__DIRECTORY"), "{causes:?}");
        assert!(causes[1].contains("CASSIOPEIA_LOGGER__FILE__ENABLED=false"), "{causes:?}");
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
