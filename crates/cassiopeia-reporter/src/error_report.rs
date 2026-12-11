//! The one place a failure is turned into a report, cause chain and all, and the help line under
//! it is written.

use crate::{backend::terminal::diagnostic_lines::diagnostic_lines, global::try_reporter};
use cassiopeia_common::environment::registry::mask;
use cassiopeia_diagnostic::{code::diagnostic_code::DiagnosticCode, diagnostic_builder::from_error, severity::Severity, verbosity::Verbosity};
use cassiopeia_terminal_style::rendering::{Stream, detect_rendering};
use std::{
    error::Error,
    io::{self, Write, stderr},
};

/// Reports a fatal error under `code`, with its full cause chain.
///
/// If the global reporter is installed the diagnostic goes through it, so it lands below the run's
/// bars and at the verbosity the run was started with. Otherwise (a failure during start-up, before
/// the reporter exists) the same diagnostic is rendered by the same function straight to stderr, so
/// the two paths cannot drift apart.
pub fn report_error(code: DiagnosticCode, error: &dyn Error) {
    let diagnostic = from_error(Severity::Error, code, error).build();

    if let Some(reporter) = try_reporter() {
        reporter.report(&diagnostic);
        return;
    }

    let stderr = stderr();
    let mut handle = stderr.lock();
    for line in diagnostic_lines(&diagnostic, Verbosity::Concise, detect_rendering(Stream::Stderr)) {
        let _ = writeln!(handle, "{}", mask(&line));
    }
}

/// Writes `line` under the fatal error [`report_error`] reported, by the same route: through the
/// global reporter when it is installed, so the line lands below the diagnostic and the run's bars
/// rather than racing their redraw, or straight to stderr before the reporter exists.
///
/// # Errors
/// Returns the I/O error when stderr cannot be written, on the path without a reporter.
pub fn report_error_help(line: &str) -> io::Result<()> {
    if let Some(reporter) = try_reporter() {
        reporter.raw_log(line);
        return Ok(());
    }

    writeln!(stderr().lock(), "{}", mask(line))
}

#[cfg(test)]
mod tests {
    use crate::{
        backend::terminal::diagnostic_lines::diagnostic_lines,
        error_report::{report_error, report_error_help},
    };
    use cassiopeia_common::error::io::{IoAction, IoError};
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, run_code::RunCode},
        diagnostic_builder::from_error,
        severity::Severity,
        verbosity::Verbosity,
    };
    use cassiopeia_terminal_style::rendering::Rendering;
    use pretty_assertions::assert_eq;
    use std::{io::Error, path::PathBuf};

    fn failure() -> IoError {
        IoError::FileOperation {
            source: Error::other("permission denied"),
            path: PathBuf::from("/out/AirQualityObserved.json"),
            action: IoAction::Write,
        }
    }

    #[test]
    fn a_help_line_written_before_the_reporter_exists_goes_straight_to_stderr() {
        // No test in this crate installs a global reporter, so this takes the stderr path.
        assert!(report_error_help("Stuck on run-failed?").is_ok());
    }

    #[test]
    fn reporting_an_error_with_a_cause_chain_does_not_panic() {
        report_error(DiagnosticCode::Run(RunCode::Failed), &failure());
    }

    #[test]
    fn the_startup_path_writes_the_cause_text_rather_than_an_empty_connector() {
        // The lines the no-reporter branch writes are exactly these, so asserting them here pins the
        // behaviour without capturing the process's stderr.
        let diagnostic = from_error(Severity::Error, DiagnosticCode::Run(RunCode::Failed), &failure()).build();

        let lines = diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain);

        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("AirQualityObserved.json"));
        assert!(lines[1].ends_with("permission denied"));
    }
}
