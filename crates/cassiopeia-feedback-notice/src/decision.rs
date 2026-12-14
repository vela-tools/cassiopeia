//! Whether a feedback notice appears now, and which one.

use crate::{
    environment::{EnvironmentOptOut, NoticeEnvironment},
    notice::Notice,
    preference::Preference,
    schedule::{FIRST_NOTICE_AFTER_RUNS, MINIMUM_INTERVAL},
    state::NoticeState,
    suppression::Suppression,
};
use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind, term_kind::TermKind};
use chrono::{DateTime, Utc};

/// Whether a feedback notice appears now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Every gate passed: show this notice.
    Show(Notice),
    /// A gate held the notice back; this is the first one, in the order the gates are checked.
    Suppressed(Suppression),
}

/// Decides whether a notice appears at `now`, given the local `state` and the process
/// `environment`.
///
/// The gates are checked in a fixed order: the stored preference, the environment's opt-out, an
/// interactive standard error, no continuous integration, a capable terminal, enough completed
/// runs, and enough time since the last notice. The first that fails is the reason reported.
#[must_use]
pub fn decide(state: &NoticeState, environment: NoticeEnvironment, now: DateTime<Utc>) -> Decision {
    first_suppression(state, environment, now).map_or_else(|| Decision::Show(Notice::at(state.notices_shown())), Decision::Suppressed)
}

/// The first gate that holds a notice back, if any.
fn first_suppression(state: &NoticeState, environment: NoticeEnvironment, now: DateTime<Utc>) -> Option<Suppression> {
    let preference = match state.preference() {
        Preference::Enabled => None,
        Preference::Disabled => Some(Suppression::OptedOutByState),
    };
    let runs = (state.runs_completed() < FIRST_NOTICE_AFTER_RUNS).then_some(Suppression::TooFewRuns);
    let interval = state
        .last_shown()
        .filter(|last_shown| now.signed_duration_since(*last_shown) < MINIMUM_INTERVAL)
        .map(|_| Suppression::TooSoon);

    [preference, environment_suppression(environment), runs, interval].into_iter().flatten().next()
}

/// The first gate of the process `environment` that holds every notice back, if any, whatever the
/// state: the environment's opt-out, a redirected standard error, continuous integration, or a dumb
/// terminal, in that order.
///
/// Nobody could see a notice in such an environment, so a run there need not even read the state.
#[must_use]
pub fn environment_suppression(environment: NoticeEnvironment) -> Option<Suppression> {
    let opt_out = match environment.opt_out() {
        EnvironmentOptOut::NotRequested => None,
        EnvironmentOptOut::Requested => Some(Suppression::OptedOutByEnvironment),
    };
    let stderr = match environment.stderr() {
        StderrKind::Terminal => None,
        StderrKind::Redirected => Some(Suppression::NotInteractive),
    };
    let ci = match environment.ci() {
        CiPresence::Absent => None,
        CiPresence::Present => Some(Suppression::Ci),
    };
    let term = match environment.term() {
        TermKind::Capable => None,
        TermKind::Dumb => Some(Suppression::DumbTerminal),
    };

    [opt_out, stderr, ci, term].into_iter().flatten().next()
}

#[cfg(test)]
mod tests {
    use crate::{
        catalogue::CATALOGUE,
        decision::{Decision, decide, environment_suppression},
        environment::{EnvironmentOptOut, NoticeEnvironment},
        notice_count::NoticeCount,
        preference::Preference,
        run_count::RunCount,
        state::NoticeState,
        suppression::Suppression,
        trailer::Trailer,
    };
    use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind, term_kind::TermKind};
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;

    fn instant(text: &str) -> DateTime<Utc> {
        text.parse().expect("the test instant must be an RFC 3339 time")
    }

    /// The moment every case decides at.
    fn now() -> DateTime<Utc> {
        instant("2026-12-07T09:00:00Z")
    }

    /// Enabled, the first notice's run count reached, never shown.
    fn base_state() -> NoticeState {
        NoticeState::new(Preference::Enabled, RunCount::new(5), None, NoticeCount::new(0))
    }

    fn state_with_runs(runs_completed: usize) -> NoticeState {
        NoticeState::new(Preference::Enabled, RunCount::new(runs_completed), None, NoticeCount::new(0))
    }

    fn state_shown_at(last_shown: &str) -> NoticeState {
        NoticeState::new(Preference::Enabled, RunCount::new(5), Some(instant(last_shown)), NoticeCount::new(1))
    }

    fn state_with_shown_count(notices_shown: usize) -> NoticeState {
        NoticeState::new(Preference::Enabled, RunCount::new(5), None, NoticeCount::new(notices_shown))
    }

    fn disabled_state() -> NoticeState {
        NoticeState::new(Preference::Disabled, RunCount::new(5), None, NoticeCount::new(0))
    }

    /// A terminal on standard error, no continuous integration, a capable terminal, no opt-out.
    fn base_environment() -> NoticeEnvironment {
        NoticeEnvironment::new(StderrKind::Terminal, CiPresence::Absent, TermKind::Capable, EnvironmentOptOut::NotRequested)
    }

    fn assert_shows(decision: Decision, message: usize, trailer: Trailer) {
        let Decision::Show(notice) = decision else {
            panic!("expected a notice, got {decision:?}");
        };
        assert_eq!(notice.message(), &CATALOGUE[message]);
        assert_eq!(notice.trailer(), trailer);
    }

    #[test]
    fn all_gates_passing_shows_the_first_message_with_the_first_trailer() {
        assert_shows(decide(&base_state(), base_environment(), now()), 0, Trailer::FindUs);
    }

    #[test]
    fn a_disabled_preference_holds_the_notice_back() {
        assert_eq!(
            decide(&disabled_state(), base_environment(), now()),
            Decision::Suppressed(Suppression::OptedOutByState)
        );
    }

    #[test]
    fn the_environment_opt_out_holds_the_notice_back() {
        let environment = NoticeEnvironment::new(StderrKind::Terminal, CiPresence::Absent, TermKind::Capable, EnvironmentOptOut::Requested);

        assert_eq!(
            decide(&base_state(), environment, now()),
            Decision::Suppressed(Suppression::OptedOutByEnvironment)
        );
    }

    #[test]
    fn a_redirected_standard_error_holds_the_notice_back() {
        let environment = NoticeEnvironment::new(StderrKind::Redirected, CiPresence::Absent, TermKind::Capable, EnvironmentOptOut::NotRequested);

        assert_eq!(decide(&base_state(), environment, now()), Decision::Suppressed(Suppression::NotInteractive));
    }

    #[test]
    fn continuous_integration_holds_the_notice_back() {
        let environment = NoticeEnvironment::new(StderrKind::Terminal, CiPresence::Present, TermKind::Capable, EnvironmentOptOut::NotRequested);

        assert_eq!(decide(&base_state(), environment, now()), Decision::Suppressed(Suppression::Ci));
    }

    #[test]
    fn a_dumb_terminal_holds_the_notice_back() {
        let environment = NoticeEnvironment::new(StderrKind::Terminal, CiPresence::Absent, TermKind::Dumb, EnvironmentOptOut::NotRequested);

        assert_eq!(decide(&base_state(), environment, now()), Decision::Suppressed(Suppression::DumbTerminal));
    }

    #[test]
    fn four_runs_are_too_few_for_a_first_notice() {
        assert_eq!(
            decide(&state_with_runs(4), base_environment(), now()),
            Decision::Suppressed(Suppression::TooFewRuns)
        );
    }

    #[test]
    fn exactly_five_runs_allow_a_first_notice() {
        assert!(matches!(decide(&state_with_runs(5), base_environment(), now()), Decision::Show(_)));
    }

    #[test]
    fn a_notice_shown_twenty_days_ago_is_too_recent() {
        assert_eq!(
            decide(&state_shown_at("2026-11-17T09:00:00Z"), base_environment(), now()),
            Decision::Suppressed(Suppression::TooSoon)
        );
    }

    #[test]
    fn a_notice_shown_exactly_twenty_one_days_ago_allows_the_next() {
        assert!(matches!(
            decide(&state_shown_at("2026-11-16T09:00:00Z"), base_environment(), now()),
            Decision::Show(_)
        ));
    }

    #[test]
    fn a_notice_shown_twenty_two_days_ago_allows_the_next() {
        assert!(matches!(
            decide(&state_shown_at("2026-11-15T09:00:00Z"), base_environment(), now()),
            Decision::Show(_)
        ));
    }

    #[test]
    fn the_first_failing_gate_in_order_is_the_reason_reported() {
        let environment = NoticeEnvironment::new(StderrKind::Terminal, CiPresence::Present, TermKind::Capable, EnvironmentOptOut::NotRequested);

        assert_eq!(
            decide(&disabled_state(), environment, now()),
            Decision::Suppressed(Suppression::OptedOutByState)
        );
    }

    #[test]
    fn a_redirected_standard_error_is_reported_before_too_few_runs() {
        let environment = NoticeEnvironment::new(StderrKind::Redirected, CiPresence::Absent, TermKind::Capable, EnvironmentOptOut::NotRequested);

        assert_eq!(
            decide(&state_with_runs(0), environment, now()),
            Decision::Suppressed(Suppression::NotInteractive)
        );
    }

    #[test]
    fn an_environment_where_a_notice_can_be_seen_holds_nothing_back() {
        assert_eq!(environment_suppression(base_environment()), None);
    }

    #[test]
    fn each_environment_gate_holds_every_notice_back() {
        let cases = [
            (
                NoticeEnvironment::new(StderrKind::Terminal, CiPresence::Absent, TermKind::Capable, EnvironmentOptOut::Requested),
                Suppression::OptedOutByEnvironment,
            ),
            (
                NoticeEnvironment::new(StderrKind::Redirected, CiPresence::Absent, TermKind::Capable, EnvironmentOptOut::NotRequested),
                Suppression::NotInteractive,
            ),
            (
                NoticeEnvironment::new(StderrKind::Terminal, CiPresence::Present, TermKind::Capable, EnvironmentOptOut::NotRequested),
                Suppression::Ci,
            ),
            (
                NoticeEnvironment::new(StderrKind::Terminal, CiPresence::Absent, TermKind::Dumb, EnvironmentOptOut::NotRequested),
                Suppression::DumbTerminal,
            ),
        ];

        for (environment, reason) in cases {
            assert_eq!(environment_suppression(environment), Some(reason), "{environment:?}");
        }
    }

    #[test]
    fn the_environment_opt_out_is_reported_before_every_other_environment_gate() {
        let environment = NoticeEnvironment::new(StderrKind::Redirected, CiPresence::Present, TermKind::Dumb, EnvironmentOptOut::Requested);

        assert_eq!(environment_suppression(environment), Some(Suppression::OptedOutByEnvironment));
    }

    #[test]
    fn the_trailer_pool_starts_over_before_the_catalogue_does() {
        assert_shows(decide(&state_with_shown_count(6), base_environment(), now()), 6, Trailer::FindUs);
    }

    #[test]
    fn the_trailer_shifts_when_the_catalogue_starts_over() {
        assert_shows(decide(&state_with_shown_count(25), base_environment(), now()), 0, Trailer::ReplyEitherWay);
    }

    #[test]
    fn both_lists_wrap_independently() {
        assert_shows(decide(&state_with_shown_count(26), base_environment(), now()), 1, Trailer::ConfidentialWork);
    }
}
