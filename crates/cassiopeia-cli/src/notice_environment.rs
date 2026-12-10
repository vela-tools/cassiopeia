//! The facts about this process a feedback notice decision depends on, read from the environment
//! and standard error.

use cassiopeia_feedback_notice::environment::{
    CI_VARIABLE,
    CiPresence,
    EnvironmentOptOut,
    NoticeEnvironment,
    OPT_OUT_VARIABLE,
    StderrKind,
    TERM_VARIABLE,
    TermKind,
};
use std::{
    env::var_os,
    io::{IsTerminal, stderr},
};

/// Reads whether standard error is a terminal and the three environment variables a feedback notice
/// decision depends on: the opt-out, `CI`, and `TERM`.
#[must_use]
pub fn notice_environment() -> NoticeEnvironment {
    let stderr_kind = if stderr().is_terminal() {
        StderrKind::Terminal
    } else {
        StderrKind::Redirected
    };
    NoticeEnvironment::new(
        stderr_kind,
        CiPresence::from_variable(var_os(CI_VARIABLE).as_deref()),
        TermKind::from_variable(var_os(TERM_VARIABLE).as_deref()),
        EnvironmentOptOut::from_variable(var_os(OPT_OUT_VARIABLE).as_deref()),
    )
}

#[cfg(test)]
mod tests {
    use crate::notice_environment::notice_environment;
    use cassiopeia_feedback_notice::environment::{CI_VARIABLE, CiPresence, EnvironmentOptOut, OPT_OUT_VARIABLE, TERM_VARIABLE, TermKind};
    use pretty_assertions::assert_eq;
    use std::env::var_os;

    #[test]
    fn each_variable_is_read_into_the_fact_it_decides() {
        let environment = notice_environment();

        assert_eq!(environment.ci(), CiPresence::from_variable(var_os(CI_VARIABLE).as_deref()));
        assert_eq!(environment.term(), TermKind::from_variable(var_os(TERM_VARIABLE).as_deref()));
        assert_eq!(environment.opt_out(), EnvironmentOptOut::from_variable(var_os(OPT_OUT_VARIABLE).as_deref()));
    }
}
