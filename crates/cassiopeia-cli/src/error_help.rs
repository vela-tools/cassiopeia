//! The help lines under a run's fatal error, as they appear on standard error.

use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind};
use cassiopeia_diagnostic::code::diagnostic_code::DiagnosticCode;
use cassiopeia_error_help::{
    code_reference::CodeReference,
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

/// Prints the help lines for a fatal error reported under `code`, when a person is watching
/// standard error.
///
/// Called once, right after the error itself is reported, so the lines are the last thing a failed
/// run prints. A line that cannot be written is logged at debug level, and the rest are left out:
/// the run has already failed, and its error has already been reported.
pub fn offer_error_help(code: DiagnosticCode) {
    let Some(lines) = error_help_lines(code, StderrKind::detect(), CiPresence::detect(), detect_rendering(Stream::Stderr)) else {
        return;
    };
    if let Err(error) = lines.iter().try_for_each(|line| report_error_help(line)) {
        debug!(%error, "no error help: standard error could not be written");
    }
}

/// The help lines for a fatal error reported under `code`, rendered for standard error: the link to
/// the code's entry in the diagnostic codes reference, then the line that says where to ask.
///
/// `None` when nobody watches standard error, or when the failure is a panic, whose crash report
/// already says where to send it. Parameterised over the facts it reads, so every case is testable
/// without a terminal.
#[must_use]
pub fn error_help_lines(code: DiagnosticCode, stderr: StderrKind, ci: CiPresence, rendering: Rendering) -> Option<[String; 2]> {
    match help_visibility(stderr, ci) {
        HelpVisibility::Shown => HelpLine::for_code(code).map(|line| {
            [
                paint(MUTED, &CodeReference::new(code).to_string(), rendering),
                paint(MUTED, &line.to_string(), rendering),
            ]
        }),
        HelpVisibility::Withheld => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::error_help::error_help_lines;
    use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind};
    use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, run_code::RunCode};
    use cassiopeia_error_help::{code_reference::CodeReference, help_line::HelpLine};
    use cassiopeia_terminal_style::rendering::Rendering;
    use pretty_assertions::assert_eq;

    const ESCAPE: char = '\u{1b}';

    const MAPPING_UNUSABLE: DiagnosticCode = DiagnosticCode::Run(RunCode::MappingUnusable);

    #[test]
    fn a_person_at_a_terminal_gets_the_code_reference_then_the_line_for_the_failure() {
        assert_eq!(
            error_help_lines(MAPPING_UNUSABLE, StderrKind::Terminal, CiPresence::Absent, Rendering::Plain),
            Some([CodeReference::new(MAPPING_UNUSABLE).to_string(), HelpLine::Input(MAPPING_UNUSABLE).to_string()])
        );
    }

    #[test]
    fn a_redirected_standard_error_gets_no_lines() {
        assert_eq!(
            error_help_lines(MAPPING_UNUSABLE, StderrKind::Redirected, CiPresence::Absent, Rendering::Plain),
            None
        );
    }

    #[test]
    fn continuous_integration_gets_no_lines() {
        assert_eq!(
            error_help_lines(MAPPING_UNUSABLE, StderrKind::Terminal, CiPresence::Present, Rendering::Plain),
            None
        );
    }

    #[test]
    fn a_stage_panic_gets_no_lines_even_at_a_terminal() {
        assert_eq!(
            error_help_lines(
                DiagnosticCode::Run(RunCode::StagePanic),
                StderrKind::Terminal,
                CiPresence::Absent,
                Rendering::Colored
            ),
            None
        );
    }

    #[test]
    fn plain_lines_carry_no_escape_codes() {
        let lines = error_help_lines(MAPPING_UNUSABLE, StderrKind::Terminal, CiPresence::Absent, Rendering::Plain);

        assert!(lines.is_some_and(|lines| lines.iter().all(|line| !line.contains(ESCAPE))));
    }

    #[test]
    fn coloured_lines_carry_escape_codes() {
        let lines = error_help_lines(MAPPING_UNUSABLE, StderrKind::Terminal, CiPresence::Absent, Rendering::Colored);

        assert!(lines.is_some_and(|lines| lines.iter().all(|line| line.contains(ESCAPE))));
    }
}
