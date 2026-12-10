//! The `feedback` command's actions: turning feedback notices on or off, and reading their status.

use crate::{error::Result, notice_environment::notice_environment};
use cassiopeia_feedback_notice::{
    decision::{Decision, decide},
    environment::NoticeEnvironment,
    preference::Preference,
    state::NoticeState,
    state_file::{load, save},
};
use chrono::{DateTime, Utc};
use getset::CopyGetters;
use std::path::Path;

/// Records `preference` in the state kept at `state_file`, creating the file when needed and keeping
/// its counts.
///
/// # Errors
///
/// [`CliError::FeedbackState`](crate::error::CliError::FeedbackState) when the state file exists but
/// cannot be read or parsed, or when it cannot be written.
pub fn set_feedback_preference(state_file: &Path, preference: Preference) -> Result<()> {
    let mut state = load(state_file)?;
    state.set_preference(preference);
    save(state_file, &state)?;
    Ok(())
}

/// What `cassiopeia feedback status` reports: the stored state, the environment it was read in, and
/// whether a notice would be due.
#[derive(Debug, Clone, Copy, PartialEq, Eq, CopyGetters)]
#[getset(get_copy = "pub")]
pub struct FeedbackStatus {
    /// The stored state.
    state: NoticeState,
    /// The environment the status was read in.
    environment: NoticeEnvironment,
    /// Whether a notice would be due, or the first reason it is held back.
    decision: Decision,
}

/// Reads the status of feedback notices from the state kept at `state_file`, decided in this
/// process's environment now.
///
/// # Errors
///
/// [`CliError::FeedbackState`](crate::error::CliError::FeedbackState) when the state file exists but
/// cannot be read or parsed.
pub fn current_feedback_status(state_file: &Path) -> Result<FeedbackStatus> {
    feedback_status(state_file, notice_environment(), Utc::now())
}

/// Reads the status of feedback notices from the state kept at `state_file`, decided in
/// `environment` at `now`.
///
/// Nothing is counted or written: asking for the status is not a run.
///
/// # Errors
///
/// [`CliError::FeedbackState`](crate::error::CliError::FeedbackState) when the state file exists but
/// cannot be read or parsed.
pub fn feedback_status(state_file: &Path, environment: NoticeEnvironment, now: DateTime<Utc>) -> Result<FeedbackStatus> {
    let state = load(state_file)?;
    Ok(FeedbackStatus {
        state,
        environment,
        decision: decide(&state, environment, now),
    })
}

#[cfg(test)]
mod tests {
    use crate::feedback::{feedback_status, set_feedback_preference};
    use cassiopeia_feedback_notice::{
        decision::Decision,
        environment::{CiPresence, EnvironmentOptOut, NoticeEnvironment, StderrKind, TermKind},
        preference::Preference,
        state::NoticeState,
        state_file::{load, save},
        suppression::Suppression,
    };
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;
    use tempfile::tempdir;

    fn now() -> DateTime<Utc> {
        "2026-12-07T09:00:00Z".parse().expect("the test instant must be an RFC 3339 time")
    }

    fn terminal(opt_out: EnvironmentOptOut) -> NoticeEnvironment {
        NoticeEnvironment::new(StderrKind::Terminal, CiPresence::Absent, TermKind::Capable, opt_out)
    }

    #[test]
    fn turning_notices_off_on_a_fresh_installation_creates_a_disabled_state() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("state").join("feedback-notices.json");

        set_feedback_preference(&path, Preference::Disabled).expect("the preference is recorded");

        assert_eq!(load(&path).expect("the state loads").preference(), Preference::Disabled);
    }

    #[test]
    fn turning_notices_back_on_restores_the_preference_and_keeps_the_counts() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        save(&path, &NoticeState::new(Preference::Enabled, 3, None, 2)).expect("the state saves");

        set_feedback_preference(&path, Preference::Disabled).expect("notices turn off");
        set_feedback_preference(&path, Preference::Enabled).expect("notices turn on");

        assert_eq!(load(&path).expect("the state loads"), NoticeState::new(Preference::Enabled, 3, None, 2));
    }

    #[test]
    fn the_status_of_a_fresh_installation_is_enabled_with_too_few_runs() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");

        let status = feedback_status(&path, terminal(EnvironmentOptOut::NotRequested), now()).expect("the status reads");

        assert_eq!(status.state(), NoticeState::default());
        assert_eq!(status.decision(), Decision::Suppressed(Suppression::TooFewRuns));
        assert!(!path.exists(), "asking for the status writes nothing");
    }

    #[test]
    fn the_status_names_the_environment_opt_out_first() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");

        let status = feedback_status(&path, terminal(EnvironmentOptOut::Requested), now()).expect("the status reads");

        assert_eq!(status.decision(), Decision::Suppressed(Suppression::OptedOutByEnvironment));
    }
}
