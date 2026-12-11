//! Whether the help line under a fatal error is printed at all.

use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind};

/// Whether the help line under a fatal error is printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpVisibility {
    /// A person is watching standard error: the line is printed.
    Shown,
    /// Standard error goes to a file, a pipe or a log collector, or continuous integration runs the
    /// process: the error stands alone, so scripted and logged output carries the diagnostic only.
    Withheld,
}

/// Whether the help line is printed, given where standard error goes and whether continuous
/// integration runs the process.
///
/// Unlike a feedback notice, the line ignores the feedback opt-outs and counts nothing: it is part of
/// the error, and the person it is for is the one stuck right now, on their first run as much as on
/// their hundredth. A dumb terminal still gets it, as plain text.
#[must_use]
pub const fn help_visibility(stderr: StderrKind, ci: CiPresence) -> HelpVisibility {
    match (stderr, ci) {
        (StderrKind::Terminal, CiPresence::Absent) => HelpVisibility::Shown,
        (StderrKind::Terminal, CiPresence::Present) | (StderrKind::Redirected, CiPresence::Absent | CiPresence::Present) => HelpVisibility::Withheld,
    }
}

#[cfg(test)]
mod tests {
    use crate::visibility::{HelpVisibility, help_visibility};
    use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_terminal_outside_continuous_integration_shows_the_line() {
        assert_eq!(help_visibility(StderrKind::Terminal, CiPresence::Absent), HelpVisibility::Shown);
    }

    #[test]
    fn a_terminal_under_continuous_integration_withholds_the_line() {
        assert_eq!(help_visibility(StderrKind::Terminal, CiPresence::Present), HelpVisibility::Withheld);
    }

    #[test]
    fn a_redirected_standard_error_withholds_the_line_with_or_without_continuous_integration() {
        assert_eq!(help_visibility(StderrKind::Redirected, CiPresence::Absent), HelpVisibility::Withheld);
        assert_eq!(help_visibility(StderrKind::Redirected, CiPresence::Present), HelpVisibility::Withheld);
    }
}
