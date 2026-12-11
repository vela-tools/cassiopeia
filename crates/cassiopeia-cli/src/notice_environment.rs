//! The facts about this process a feedback notice decision depends on, read from the environment
//! and standard error.

use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind, term_kind::TermKind};
use cassiopeia_feedback_notice::environment::{EnvironmentOptOut, NoticeEnvironment, OPT_OUT_VARIABLE};
use std::env::var_os;

/// Reads whether standard error is a terminal and the three environment variables a feedback notice
/// decision depends on: the opt-out, `CI`, and `TERM`.
#[must_use]
pub fn notice_environment() -> NoticeEnvironment {
    NoticeEnvironment::new(
        StderrKind::detect(),
        CiPresence::detect(),
        TermKind::detect(),
        EnvironmentOptOut::from_variable(var_os(OPT_OUT_VARIABLE).as_deref()),
    )
}

#[cfg(test)]
mod tests {
    use crate::notice_environment::notice_environment;
    use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind, term_kind::TermKind};
    use cassiopeia_feedback_notice::environment::{EnvironmentOptOut, OPT_OUT_VARIABLE};
    use pretty_assertions::assert_eq;
    use std::env::var_os;

    #[test]
    fn each_fact_is_read_from_the_process() {
        let environment = notice_environment();

        assert_eq!(environment.stderr(), StderrKind::detect());
        assert_eq!(environment.ci(), CiPresence::detect());
        assert_eq!(environment.term(), TermKind::detect());
        assert_eq!(environment.opt_out(), EnvironmentOptOut::from_variable(var_os(OPT_OUT_VARIABLE).as_deref()));
    }
}
