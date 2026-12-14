//! The facts about the running process that decide whether a feedback notice may appear.
//!
//! Who reads the console (standard error, continuous integration, the terminal type) is
//! `cassiopeia-console-audience`'s; this module adds the notices' own opt-out and gathers the four
//! facts the decision reads. The command line reads the opt-out variable; this module only turns
//! what it read into a domain value, so the mapping is testable without touching the real
//! environment.

use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind, term_kind::TermKind};
use getset::CopyGetters;
use std::{ffi::OsStr, str::FromStr};
use strum::EnumString;

/// The environment variable that turns notices off without touching the state file, for containers
/// and fleets: `off` or `disabled` turns them off.
///
/// `DO_NOT_TRACK` is deliberately not read. It is a telemetry switch, and honoring it would imply
/// that Cassiopeia tracks by default, which it does not.
pub const OPT_OUT_VARIABLE: &str = "CASSIOPEIA_FEEDBACK_NOTICES";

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

/// Whether the environment turns notices off.
///
/// The variable takes the words of `cassiopeia feedback off` and `on`, and those of the preference
/// they record, in any case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumString)]
#[strum(ascii_case_insensitive)]
pub enum EnvironmentOptOut {
    /// [`OPT_OUT_VARIABLE`] is `off` or `disabled`.
    #[strum(serialize = "off", serialize = "disabled")]
    Requested,
    /// [`OPT_OUT_VARIABLE`] is unset, `on`, `enabled`, or anything else.
    #[strum(serialize = "on", serialize = "enabled")]
    NotRequested,
}

impl EnvironmentOptOut {
    /// Reads the value of [`OPT_OUT_VARIABLE`]: only `off` and `disabled` turn notices off.
    #[must_use]
    pub fn from_variable(value: Option<&OsStr>) -> EnvironmentOptOut {
        match value.and_then(OsStr::to_str).map(EnvironmentOptOut::from_str) {
            Some(Ok(opt_out)) => opt_out,
            Some(Err(_)) | None => EnvironmentOptOut::NotRequested,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::environment::EnvironmentOptOut;
    use pretty_assertions::assert_eq;
    use std::ffi::OsStr;

    #[test]
    fn off_or_disabled_in_the_opt_out_variable_turns_notices_off_in_any_case() {
        for value in ["off", "disabled", "OFF", "Disabled"] {
            assert_eq!(
                EnvironmentOptOut::from_variable(Some(OsStr::new(value))),
                EnvironmentOptOut::Requested,
                "{value}"
            );
        }
    }

    #[test]
    fn on_enabled_empty_or_unset_opt_out_variables_leave_notices_on() {
        assert_eq!(EnvironmentOptOut::from_variable(Some(OsStr::new("on"))), EnvironmentOptOut::NotRequested);
        assert_eq!(EnvironmentOptOut::from_variable(Some(OsStr::new("enabled"))), EnvironmentOptOut::NotRequested);
        assert_eq!(EnvironmentOptOut::from_variable(Some(OsStr::new(""))), EnvironmentOptOut::NotRequested);
        assert_eq!(EnvironmentOptOut::from_variable(None), EnvironmentOptOut::NotRequested);
    }

    #[test]
    fn an_unrecognized_opt_out_value_leaves_notices_on() {
        assert_eq!(EnvironmentOptOut::from_variable(Some(OsStr::new("1"))), EnvironmentOptOut::NotRequested);
    }
}
