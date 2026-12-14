//! The `feedback` command's actions: turning feedback notices on or off, and reading their status.

use crate::{error::Result, notice_environment::notice_environment};
use cassiopeia_feedback_notice::{
    decision::{Decision, decide},
    environment::NoticeEnvironment,
    locked_state_file::LockedStateFile,
    preference::Preference,
    state::NoticeState,
    state_file::{StoredState, load},
};
use chrono::{DateTime, Utc};
use getset::{CopyGetters, Getters};
use std::path::Path;

/// What the state file held before `cassiopeia feedback on` or `cassiopeia feedback off` recorded
/// the preference in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriorState {
    /// A feedback notice state, or no file yet: its counts are kept.
    Readable,
    /// A damaged file, replaced by a fresh state, so runs are counted from zero again.
    Damaged,
}

/// Records `preference` in the state kept at `state_file`, creating the file when needed and keeping
/// its counts, and says what the file held before.
///
/// The state file is held from the read to the write, so a run counting itself at the same moment
/// cannot write the old preference back over this one. A damaged file is replaced by a fresh state
/// that records `preference`.
///
/// # Errors
///
/// [`CliError::FeedbackState`](crate::error::CliError::FeedbackState) when the state file cannot be
/// locked, exists but cannot be read, or cannot be written.
pub fn set_feedback_preference(state_file: &Path, preference: Preference) -> Result<PriorState> {
    let held = LockedStateFile::open(state_file)?;
    let (mut state, prior) = match held.load()? {
        StoredState::Readable(state) => (state, PriorState::Readable),
        // Only this command replaces a damaged file: it names the preference the user wants, and
        // a damaged file could otherwise never record one.
        StoredState::Damaged(_) => (NoticeState::default(), PriorState::Damaged),
    };
    state.set_preference(preference);
    held.save(&state)?;
    Ok(prior)
}

/// What `cassiopeia feedback status` reports: what the state file holds, and the environment it
/// was read in.
#[derive(Debug, Getters, CopyGetters)]
pub struct FeedbackStatus {
    /// What the state file holds, and whether a notice would be due.
    #[getset(get = "pub")]
    reading: StateReading,
    /// The environment the status was read in.
    #[getset(get_copy = "pub")]
    environment: NoticeEnvironment,
}

/// What `cassiopeia feedback status` read from the state file.
#[derive(Debug)]
pub enum StateReading {
    /// A feedback notice state, or a fresh one when no file exists yet.
    Readable {
        /// The stored state.
        state: NoticeState,
        /// Whether a notice would be due, or the first reason it is held back.
        decision: Decision,
    },
    /// A file that holds no feedback notice state, with why it does not: no notice appears until
    /// `cassiopeia feedback on` or `cassiopeia feedback off` replaces it.
    Damaged(serde_json::Error),
}

/// Reads the status of feedback notices from the state kept at `state_file`, decided in this
/// process's environment now.
///
/// # Errors
///
/// [`CliError::FeedbackState`](crate::error::CliError::FeedbackState) when the state file exists but
/// cannot be read.
pub fn current_feedback_status(state_file: &Path) -> Result<FeedbackStatus> {
    feedback_status(state_file, notice_environment(), Utc::now())
}

/// Reads the status of feedback notices from the state kept at `state_file`, decided in
/// `environment` at `now`.
///
/// Nothing is counted or written, not even a damaged file: asking for the status is not a run.
///
/// # Errors
///
/// [`CliError::FeedbackState`](crate::error::CliError::FeedbackState) when the state file exists but
/// cannot be read.
pub fn feedback_status(state_file: &Path, environment: NoticeEnvironment, now: DateTime<Utc>) -> Result<FeedbackStatus> {
    let reading = match load(state_file)? {
        StoredState::Readable(state) => StateReading::Readable {
            state,
            decision: decide(&state, environment, now),
        },
        StoredState::Damaged(reason) => StateReading::Damaged(reason),
    };
    Ok(FeedbackStatus { reading, environment })
}

#[cfg(test)]
mod tests {
    use crate::{
        error::CliError,
        feedback::{PriorState, StateReading, feedback_status, set_feedback_preference},
    };
    use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind, term_kind::TermKind};
    use cassiopeia_feedback_notice::{
        decision::Decision,
        environment::{EnvironmentOptOut, NoticeEnvironment},
        error::StateFileError,
        locked_state_file::LockedStateFile,
        notice_count::NoticeCount,
        preference::Preference,
        run_count::RunCount,
        state::NoticeState,
        state_file::{StoredState, load},
        suppression::Suppression,
    };
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;
    use std::{
        fs::{read, write},
        path::Path,
        thread,
        time::Duration,
    };
    use tempfile::tempdir;

    fn now() -> DateTime<Utc> {
        "2026-12-07T09:00:00Z".parse().expect("the test instant must be an RFC 3339 time")
    }

    fn terminal(opt_out: EnvironmentOptOut) -> NoticeEnvironment {
        NoticeEnvironment::new(StderrKind::Terminal, CiPresence::Absent, TermKind::Capable, opt_out)
    }

    /// Saves `state` at `path` as any command would, under the lock.
    fn stored(path: &Path, state: &NoticeState) {
        LockedStateFile::open(path).and_then(|held| held.save(state)).expect("the state saves");
    }

    /// The state `path` holds, failing the test when it is damaged or cannot be read.
    fn readable(path: &Path) -> NoticeState {
        let Ok(StoredState::Readable(state)) = load(path) else {
            panic!("expected a readable state at {}", path.display());
        };
        state
    }

    /// `text` as Notepad saves a file as UTF-16: little-endian, after a byte order mark.
    fn utf_16(text: &str) -> Vec<u8> {
        format!("\u{feff}{text}").encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// The state and the decision a status read, failing the test when the file was damaged.
    fn read_status(reading: &StateReading) -> (NoticeState, Decision) {
        let StateReading::Readable { state, decision } = reading else {
            panic!("expected a readable state, got {reading:?}");
        };
        (*state, *decision)
    }

    #[test]
    fn turning_notices_off_on_a_fresh_installation_creates_a_disabled_state() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("state").join("feedback-notices.json");

        let prior = set_feedback_preference(&path, Preference::Disabled).expect("the preference is recorded");

        assert_eq!(prior, PriorState::Readable);
        assert_eq!(readable(&path).preference(), Preference::Disabled);
    }

    #[test]
    fn turning_notices_back_on_restores_the_preference_and_keeps_the_counts() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        stored(&path, &NoticeState::new(Preference::Enabled, RunCount::new(3), None, NoticeCount::new(2)));

        set_feedback_preference(&path, Preference::Disabled).expect("notices turn off");
        set_feedback_preference(&path, Preference::Enabled).expect("notices turn on");

        assert_eq!(
            readable(&path),
            NoticeState::new(Preference::Enabled, RunCount::new(3), None, NoticeCount::new(2))
        );
    }

    #[test]
    fn turning_notices_off_replaces_a_damaged_state_file_with_a_fresh_disabled_state() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        write(&path, "{ not json").expect("the damaged file is written");

        let prior = set_feedback_preference(&path, Preference::Disabled).expect("the damaged file is replaced");

        assert_eq!(prior, PriorState::Damaged);
        assert_eq!(
            readable(&path),
            NoticeState::new(Preference::Disabled, RunCount::new(0), None, NoticeCount::new(0))
        );
    }

    #[test]
    fn turning_notices_on_replaces_a_damaged_state_file_with_a_fresh_enabled_state() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        write(&path, r#"{"preference":"maybe"}"#).expect("the damaged file is written");

        let prior = set_feedback_preference(&path, Preference::Enabled).expect("the damaged file is replaced");

        assert_eq!(prior, PriorState::Damaged);
        assert_eq!(readable(&path), NoticeState::default());
    }

    #[test]
    fn turning_notices_on_replaces_a_state_file_saved_as_utf_16() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        write(
            &path,
            utf_16(r#"{"preference":"disabled","runs_completed":4,"last_shown":null,"notices_shown":1}"#),
        )
        .expect("the file is written");

        let prior = set_feedback_preference(&path, Preference::Enabled).expect("the file is replaced");

        assert_eq!(prior, PriorState::Damaged);
        assert_eq!(readable(&path), NoticeState::default());
    }

    #[test]
    fn turning_notices_off_replaces_a_state_file_saved_as_utf_16() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        write(
            &path,
            utf_16(r#"{"preference":"enabled","runs_completed":4,"last_shown":null,"notices_shown":1}"#),
        )
        .expect("the file is written");

        let prior = set_feedback_preference(&path, Preference::Disabled).expect("the file is replaced");

        assert_eq!(prior, PriorState::Damaged);
        assert_eq!(
            readable(&path),
            NoticeState::new(Preference::Disabled, RunCount::new(0), None, NoticeCount::new(0))
        );
    }

    #[test]
    fn a_state_file_that_cannot_be_read_is_still_an_error() {
        let folder = tempdir().expect("a temporary folder");

        let error = set_feedback_preference(folder.path(), Preference::Disabled).expect_err("a folder is no state file");

        assert!(matches!(error, CliError::FeedbackState(StateFileError::Read { .. })), "{error:?}");
    }

    #[test]
    fn turning_notices_off_waits_for_a_run_holding_the_state_and_keeps_what_the_run_wrote() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        stored(&path, &NoticeState::new(Preference::Enabled, RunCount::new(3), None, NoticeCount::new(0)));

        let prior = thread::scope(|scope| {
            // A run holds the state while it counts itself.
            let run = LockedStateFile::open(&path).expect("the run locks the state");
            let Ok(StoredState::Readable(mut counted)) = run.load() else {
                panic!("expected a readable state");
            };
            let turning_off = scope.spawn(|| set_feedback_preference(&path, Preference::Disabled));

            // Unlocked, `feedback off` would read and write in this pause, and the run's save below
            // would then turn notices back on.
            thread::sleep(Duration::from_millis(200));
            assert!(!turning_off.is_finished(), "feedback off went ahead while a run held the state");

            counted.record_run();
            run.save(&counted).expect("the run saves");
            drop(run);
            turning_off.join().expect("the thread ends").expect("notices turn off")
        });

        assert_eq!(prior, PriorState::Readable);
        assert_eq!(
            readable(&path),
            NoticeState::new(Preference::Disabled, RunCount::new(4), None, NoticeCount::new(0))
        );
    }

    #[test]
    fn the_status_of_a_fresh_installation_is_enabled_with_too_few_runs() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");

        let status = feedback_status(&path, terminal(EnvironmentOptOut::NotRequested), now()).expect("the status reads");

        assert_eq!(
            read_status(status.reading()),
            (NoticeState::default(), Decision::Suppressed(Suppression::TooFewRuns))
        );
        assert!(!path.exists(), "asking for the status writes nothing");
    }

    #[test]
    fn the_status_names_the_environment_opt_out_first() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");

        let status = feedback_status(&path, terminal(EnvironmentOptOut::Requested), now()).expect("the status reads");

        assert_eq!(read_status(status.reading()).1, Decision::Suppressed(Suppression::OptedOutByEnvironment));
    }

    #[test]
    fn the_status_of_a_damaged_state_file_reports_the_damage_and_leaves_the_file_untouched() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        write(&path, "{ not json").expect("the damaged file is written");

        let status = feedback_status(&path, terminal(EnvironmentOptOut::NotRequested), now()).expect("a damaged file is reported, not failed on");

        assert!(matches!(status.reading(), StateReading::Damaged(_)), "{status:?}");
        assert_eq!(read(&path).expect("the file reads"), b"{ not json");
    }

    #[test]
    fn the_status_of_a_state_file_saved_as_utf_16_reports_the_damage_and_leaves_the_file_untouched() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        let saved = utf_16(r#"{"preference":"enabled","runs_completed":4,"last_shown":null,"notices_shown":1}"#);
        write(&path, &saved).expect("the file is written");

        let status = feedback_status(&path, terminal(EnvironmentOptOut::NotRequested), now()).expect("the file is reported, not failed on");

        assert!(matches!(status.reading(), StateReading::Damaged(_)), "{status:?}");
        assert_eq!(read(&path).expect("the file reads"), saved);
    }
}
