//! The facts about the running process that decide whether a feedback notice may appear.
//!
//! The command line reads the process environment and standard error; this module only turns what
//! it read into domain values, so every mapping is testable without touching the real environment.

use crate::preference::Preference;
use getset::CopyGetters;
use std::{ffi::OsStr, str::FromStr};

/// The environment variable that turns notices off without touching the state file, for containers
/// and fleets: `disabled` turns them off.
///
/// `DO_NOT_TRACK` is deliberately not read. It is a telemetry switch, and honouring it would imply
/// that Cassiopeia tracks by default, which it does not.
pub const OPT_OUT_VARIABLE: &str = "CASSIOPEIA_FEEDBACK_NOTICES";

/// The environment variable continuous integration services set.
pub const CI_VARIABLE: &str = "CI";

/// The environment variable that names the terminal type.
pub const TERM_VARIABLE: &str = "TERM";

/// The facts about the running process that decide whether a feedback notice may appear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, CopyGetters)]
#[getset(get_copy = "pub")]
pub struct NoticeEnvironment {
    /// Whether standard error, where a notice is printed, is a terminal.
    stderr: StderrKind,
    /// Whether the process runs under continuous integration.
    ci: CiPresence,
    /// Whether the terminal can show more than bare text.
    term: TermKind,
    /// Whether the environment turns notices off.
    opt_out: EnvironmentOptOut,
}

impl NoticeEnvironment {
    /// The environment made of these four facts.
    #[must_use]
    pub const fn new(stderr: StderrKind, ci: CiPresence, term: TermKind, opt_out: EnvironmentOptOut) -> NoticeEnvironment {
        NoticeEnvironment { stderr, ci, term, opt_out }
    }
}

/// Whether standard error is attached to a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StderrKind {
    /// A person is watching standard error.
    Terminal,
    /// Standard error goes to a file, a pipe, or a log collector.
    Redirected,
}

/// Whether the process runs under continuous integration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiPresence {
    /// The `CI` variable is set to a value.
    Present,
    /// The `CI` variable is unset or empty.
    Absent,
}

impl CiPresence {
    /// Reads the value of the `CI` variable: any non-empty value means continuous integration.
    #[must_use]
    pub fn from_variable(value: Option<&OsStr>) -> CiPresence {
        match value {
            Some(value) if !value.is_empty() => CiPresence::Present,
            Some(_) | None => CiPresence::Absent,
        }
    }
}

/// Whether the terminal can show more than bare text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TermKind {
    /// `TERM` is `dumb`: an editor buffer or a minimal console.
    Dumb,
    /// Any other terminal type, or none named.
    Capable,
}

impl TermKind {
    /// Reads the value of the `TERM` variable.
    #[must_use]
    pub fn from_variable(value: Option<&OsStr>) -> TermKind {
        match value {
            Some(value) if value == "dumb" => TermKind::Dumb,
            Some(_) | None => TermKind::Capable,
        }
    }
}

/// Whether the environment turns notices off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvironmentOptOut {
    /// [`OPT_OUT_VARIABLE`] is `disabled`.
    Requested,
    /// [`OPT_OUT_VARIABLE`] is unset, `enabled`, or anything else.
    NotRequested,
}

impl EnvironmentOptOut {
    /// Reads the value of [`OPT_OUT_VARIABLE`]: only `disabled` turns notices off.
    #[must_use]
    pub fn from_variable(value: Option<&OsStr>) -> EnvironmentOptOut {
        match value.and_then(OsStr::to_str).map(Preference::from_str) {
            Some(Ok(Preference::Disabled)) => EnvironmentOptOut::Requested,
            Some(Ok(Preference::Enabled) | Err(_)) | None => EnvironmentOptOut::NotRequested,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::environment::{CiPresence, EnvironmentOptOut, TermKind};
    use pretty_assertions::assert_eq;
    use std::ffi::OsStr;

    #[test]
    fn disabled_in_the_opt_out_variable_turns_notices_off() {
        assert_eq!(EnvironmentOptOut::from_variable(Some(OsStr::new("disabled"))), EnvironmentOptOut::Requested);
    }

    #[test]
    fn enabled_empty_or_unset_opt_out_variables_leave_notices_on() {
        assert_eq!(EnvironmentOptOut::from_variable(Some(OsStr::new("enabled"))), EnvironmentOptOut::NotRequested);
        assert_eq!(EnvironmentOptOut::from_variable(Some(OsStr::new(""))), EnvironmentOptOut::NotRequested);
        assert_eq!(EnvironmentOptOut::from_variable(None), EnvironmentOptOut::NotRequested);
    }

    #[test]
    fn an_unrecognised_opt_out_value_leaves_notices_on() {
        assert_eq!(EnvironmentOptOut::from_variable(Some(OsStr::new("1"))), EnvironmentOptOut::NotRequested);
    }

    #[test]
    fn any_non_empty_ci_value_means_continuous_integration() {
        assert_eq!(CiPresence::from_variable(Some(OsStr::new("true"))), CiPresence::Present);
        assert_eq!(CiPresence::from_variable(Some(OsStr::new("1"))), CiPresence::Present);
    }

    #[test]
    fn an_unset_or_empty_ci_variable_means_no_continuous_integration() {
        assert_eq!(CiPresence::from_variable(None), CiPresence::Absent);
        assert_eq!(CiPresence::from_variable(Some(OsStr::new(""))), CiPresence::Absent);
    }

    #[test]
    fn a_dumb_terminal_is_recognised() {
        assert_eq!(TermKind::from_variable(Some(OsStr::new("dumb"))), TermKind::Dumb);
    }

    #[test]
    fn any_other_terminal_or_none_is_capable() {
        assert_eq!(TermKind::from_variable(Some(OsStr::new("xterm-256color"))), TermKind::Capable);
        assert_eq!(TermKind::from_variable(None), TermKind::Capable);
    }
}
