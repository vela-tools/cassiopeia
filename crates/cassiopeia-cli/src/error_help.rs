//! The help line under a run's fatal error, as it appears on standard error.

use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind};
use cassiopeia_diagnostic::code::diagnostic_code::DiagnosticCode;
use cassiopeia_error_help::{
    help_line::HelpLine,
    visibility::{HelpVisibility, help_visibility},
};
use cassiopeia_reporter::error_report::report_error_help;
use cassiopeia_terminal_style::{
    paint::paint,
    palette::MUTED,
    rendering::{Rendering, Stream, detect_rendering},
};
use tracing::debug;

/// Prints the help line for a fatal error reported under `code`, when a person is watching standard
/// error.
///
/// Called once, right after the error itself is reported, so the line is the last thing a failed run
/// prints. A line that cannot be written is logged at debug level: the run has already failed, and
/// its error has already been reported.
pub fn offer_error_help(code: DiagnosticCode) {
    let Some(text) = error_help_text(code, StderrKind::detect(), CiPresence::detect(), detect_rendering(Stream::Stderr)) else {
        return;
    };
    if let Err(error) = report_error_help(&text) {
        debug!(%error, "no error help: standard error could not be written");
    }
}

/// The help line for a fatal error reported under `code`, rendered for standard error, or `None`
/// when nobody watches standard error or the failure is a panic, whose crash report already says
/// where to send it.
///
/// Parameterised over the facts it reads, so every case is testable without a terminal.
#[must_use]
pub fn error_help_text(code: DiagnosticCode, stderr: StderrKind, ci: CiPresence, rendering: Rendering) -> Option<String> {
    match help_visibility(stderr, ci) {
        HelpVisibility::Shown => HelpLine::for_code(code).map(|line| paint(MUTED, &line.to_string(), rendering)),
        HelpVisibility::Withheld => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::error_help::error_help_text;
    use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind};
    use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, run_code::RunCode};
    use cassiopeia_error_help::help_line::HelpLine;
    use cassiopeia_terminal_style::rendering::Rendering;
    use pretty_assertions::assert_eq;

    const ESCAPE: char = '\u{1b}';

    const MAPPING_UNUSABLE: DiagnosticCode = DiagnosticCode::Run(RunCode::MappingUnusable);

    #[test]
    fn a_person_at_a_terminal_gets_the_line_for_the_failure() {
        assert_eq!(
            error_help_text(MAPPING_UNUSABLE, StderrKind::Terminal, CiPresence::Absent, Rendering::Plain),
            Some(HelpLine::Input(MAPPING_UNUSABLE).to_string())
        );
    }

    #[test]
    fn a_redirected_standard_error_gets_no_line() {
        assert_eq!(
            error_help_text(MAPPING_UNUSABLE, StderrKind::Redirected, CiPresence::Absent, Rendering::Plain),
            None
        );
    }

    #[test]
    fn continuous_integration_gets_no_line() {
        assert_eq!(
            error_help_text(MAPPING_UNUSABLE, StderrKind::Terminal, CiPresence::Present, Rendering::Plain),
            None
        );
    }

    #[test]
    fn a_stage_panic_gets_no_line_even_at_a_terminal() {
        assert_eq!(
            error_help_text(
                DiagnosticCode::Run(RunCode::StagePanic),
                StderrKind::Terminal,
                CiPresence::Absent,
                Rendering::Colored
            ),
            None
        );
    }

    #[test]
    fn a_plain_line_carries_no_escape_codes() {
        let text = error_help_text(MAPPING_UNUSABLE, StderrKind::Terminal, CiPresence::Absent, Rendering::Plain);

        assert!(text.is_some_and(|text| !text.contains(ESCAPE)));
    }

    #[test]
    fn a_coloured_line_carries_escape_codes() {
        let text = error_help_text(MAPPING_UNUSABLE, StderrKind::Terminal, CiPresence::Absent, Rendering::Colored);

        assert!(text.is_some_and(|text| text.contains(ESCAPE)));
    }
}
