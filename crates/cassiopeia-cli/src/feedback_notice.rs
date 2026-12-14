//! Counting a successful run, and printing a feedback notice when one is due.

use crate::{feedback_notice_report::render_notice, notice_environment::notice_environment};
use cassiopeia_feedback_notice::{
    decision::{Decision, decide, environment_suppression},
    environment::NoticeEnvironment,
    locked_state_file::LockedStateFile,
    state_file::StoredState,
    suppression::Suppression,
};
use cassiopeia_terminal_style::rendering::{Rendering, Stream, detect_rendering};
use chrono::{DateTime, Utc};
use std::{
    io::{Write, stderr},
    path::Path,
};
use tracing::debug;

/// Counts a successful run of a command that may show a feedback notice, and prints the notice to
/// standard error, after a blank line, when one is due.
///
/// Called once, after the command's own output, so standard output is never touched.
pub fn offer_feedback_notice(state_file: &Path) {
    if let Some(text) = notice_after_run(state_file, notice_environment(), Utc::now(), detect_rendering(Stream::Stderr)) {
        print_notice(&text, &mut stderr().lock());
    }
}

/// Writes the notice `text` to `sink` after a blank line.
///
/// A sink that refuses it, such as a terminal closed while the command ran, loses the notice, and the
/// reason is logged at debug level: the command has succeeded, so a notice must not fail it, as
/// `eprintln!` would by panicking.
fn print_notice(text: &str, sink: &mut impl Write) {
    if let Err(error) = writeln!(sink, "\n{text}") {
        debug!(%error, "no feedback notice: standard error could not be written");
    }
}

/// Counts a successful run in the state kept at `state_file`, and returns the text of the notice
/// due after it, if any.
///
/// A run is counted only while a person could see a notice: when notices are turned off, standard
/// error is not a terminal, the run is part of continuous integration, or the terminal is dumb,
/// nothing is counted and nothing is written. An environment that holds every notice back leaves
/// the state folder untouched, so such a run reads nothing and creates no file. The state file is
/// rewritten only when the state changes, so once the first notice's run count is reached, an
/// ordinary run leaves it alone.
///
/// The state file is held from the read to the write, so a `cassiopeia feedback off` at the same
/// moment is never written over. The lock is only tried, never waited for: the run's own work is
/// done, and a wait would keep the command from exiting, past Ctrl+C, only for a notice. While
/// another command holds the state, the run is not counted and shows no notice. A state file that
/// cannot be locked, read, or written, or that is damaged, means no notice, and the reason is logged
/// at debug level: the run itself has succeeded, and a notice that could not be recorded would
/// repeat on every run. A damaged file is left as it is, for `cassiopeia feedback on` or `off` to
/// replace.
#[must_use]
pub fn notice_after_run(state_file: &Path, environment: NoticeEnvironment, now: DateTime<Utc>, rendering: Rendering) -> Option<String> {
    if environment_suppression(environment).is_some() {
        return None;
    }
    let held = LockedStateFile::try_open(state_file)
        .inspect_err(|error| debug!(%error, "no feedback notice: the state could not be locked"))
        .ok()?;
    let before = match held.load() {
        Ok(StoredState::Readable(state)) => state,
        Ok(StoredState::Damaged(error)) => {
            debug!(%error, "no feedback notice: the state file is damaged");
            return None;
        }
        Err(error) => {
            debug!(%error, "no feedback notice: the state could not be loaded");
            return None;
        }
    };
    let mut state = before;
    state.record_run();

    let notice = match decide(&state, environment, now) {
        Decision::Suppressed(
            Suppression::OptedOutByState | Suppression::OptedOutByEnvironment | Suppression::NotInteractive | Suppression::Ci | Suppression::DumbTerminal,
        ) => return None,
        Decision::Suppressed(Suppression::TooFewRuns | Suppression::TooSoon) => None,
        Decision::Show(notice) => {
            state.record_shown(now);
            Some(notice)
        }
    };

    if state != before {
        held.save(&state)
            .inspect_err(|error| debug!(%error, "no feedback notice: the state could not be saved"))
            .ok()?;
    }
    notice.map(|notice| render_notice(&notice, rendering))
}

#[cfg(test)]
mod tests {
    use crate::feedback_notice::{notice_after_run, print_notice};
    use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind, term_kind::TermKind};
    use cassiopeia_feedback_notice::{
        catalogue::CATALOGUE,
        environment::{EnvironmentOptOut, NoticeEnvironment},
        locked_state_file::LockedStateFile,
        notice_count::NoticeCount,
        preference::Preference,
        run_count::RunCount,
        state::NoticeState,
        state_file::{StoredState, load},
    };
    use cassiopeia_terminal_style::rendering::Rendering;
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;
    #[cfg(unix)]
    use std::{
        fs::{Permissions, create_dir, set_permissions},
        os::unix::fs::PermissionsExt,
    };
    use std::{
        fs::{read, read_dir, write},
        path::{Path, PathBuf},
        sync::mpsc,
        thread,
        time::Duration,
    };
    use tempfile::{TempDir, tempdir};

    fn now() -> DateTime<Utc> {
        "2026-12-07T09:00:00Z".parse().expect("the test instant must be an RFC 3339 time")
    }

    fn terminal() -> NoticeEnvironment {
        NoticeEnvironment::new(StderrKind::Terminal, CiPresence::Absent, TermKind::Capable, EnvironmentOptOut::NotRequested)
    }

    fn redirected() -> NoticeEnvironment {
        NoticeEnvironment::new(StderrKind::Redirected, CiPresence::Absent, TermKind::Capable, EnvironmentOptOut::NotRequested)
    }

    fn opted_out_by_environment() -> NoticeEnvironment {
        NoticeEnvironment::new(StderrKind::Terminal, CiPresence::Absent, TermKind::Capable, EnvironmentOptOut::Requested)
    }

    fn state_file() -> (TempDir, PathBuf) {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        (folder, path)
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

    #[test]
    fn the_fifth_run_in_a_terminal_shows_the_first_notice_and_records_it() {
        let (_folder, path) = state_file();
        stored(&path, &NoticeState::new(Preference::Enabled, RunCount::new(4), None, NoticeCount::new(0)));

        let text = notice_after_run(&path, terminal(), now(), Rendering::Plain).expect("a notice is due");

        assert!(text.starts_with(&CATALOGUE[0].to_string()));
        let state = readable(&path);
        assert_eq!(state.last_shown(), Some(now()));
        assert_eq!(state.notices_shown(), NoticeCount::new(1));
        assert_eq!(state.runs_completed(), RunCount::new(5));
    }

    #[test]
    fn a_notice_is_printed_after_a_blank_line() {
        let mut printed = Vec::new();

        print_notice("Tell us.\nHide these messages: cassiopeia feedback off", &mut printed);

        assert_eq!(printed, b"\nTell us.\nHide these messages: cassiopeia feedback off\n");
    }

    #[test]
    fn a_notice_standard_error_refuses_is_let_go_without_a_panic() {
        // A slice with no room refuses every byte, as a closed terminal does.
        let mut refusing: &mut [u8] = &mut [];

        print_notice("Tell us.", &mut refusing);
    }

    #[test]
    fn an_early_run_in_a_terminal_is_counted_without_a_notice() {
        let (_folder, path) = state_file();

        assert_eq!(notice_after_run(&path, terminal(), now(), Rendering::Plain), None);
        assert_eq!(readable(&path).runs_completed(), RunCount::new(1));
    }

    #[test]
    fn a_run_with_standard_error_redirected_shows_nothing_and_creates_no_file() {
        let (folder, path) = state_file();

        assert_eq!(notice_after_run(&path, redirected(), now(), Rendering::Plain), None);
        assert_eq!(read_dir(folder.path()).expect("the folder lists").count(), 0, "not even a lock file");
    }

    #[test]
    fn a_redirected_run_never_records_a_notice_as_shown() {
        let (_folder, path) = state_file();
        let ready = NoticeState::new(Preference::Enabled, RunCount::new(5), None, NoticeCount::new(0));
        stored(&path, &ready);

        assert_eq!(notice_after_run(&path, redirected(), now(), Rendering::Plain), None);
        assert_eq!(readable(&path), ready);
    }

    #[test]
    fn notices_turned_off_by_the_state_leave_the_file_unchanged() {
        let (_folder, path) = state_file();
        let disabled = NoticeState::new(Preference::Disabled, RunCount::new(2), None, NoticeCount::new(0));
        stored(&path, &disabled);

        assert_eq!(notice_after_run(&path, terminal(), now(), Rendering::Plain), None);
        assert_eq!(readable(&path), disabled);
    }

    #[test]
    fn notices_turned_off_by_the_environment_create_no_file() {
        let (folder, path) = state_file();

        assert_eq!(notice_after_run(&path, opted_out_by_environment(), now(), Rendering::Plain), None);
        assert_eq!(read_dir(folder.path()).expect("the folder lists").count(), 0, "not even a lock file");
    }

    #[test]
    fn a_notice_too_soon_after_the_last_shows_nothing_and_keeps_the_state() {
        let (_folder, path) = state_file();
        let last_shown = "2026-11-30T09:00:00Z".parse().expect("the test instant must be an RFC 3339 time");
        let recent = NoticeState::new(Preference::Enabled, RunCount::new(5), Some(last_shown), NoticeCount::new(1));
        stored(&path, &recent);

        assert_eq!(notice_after_run(&path, terminal(), now(), Rendering::Plain), None);
        assert_eq!(readable(&path), recent);
    }

    #[test]
    fn a_damaged_state_file_shows_nothing_and_is_left_untouched() {
        let (_folder, path) = state_file();
        write(&path, "{ not json").expect("the damaged file is written");

        assert_eq!(notice_after_run(&path, terminal(), now(), Rendering::Plain), None);
        assert_eq!(read(&path).expect("the file reads"), b"{ not json");
    }

    #[test]
    fn a_run_while_feedback_off_holds_the_state_goes_on_at_once_without_a_notice_and_counts_nothing() {
        let (_folder, path) = state_file();
        stored(&path, &NoticeState::new(Preference::Enabled, RunCount::new(4), None, NoticeCount::new(0)));
        let turned_off = NoticeState::new(Preference::Disabled, RunCount::new(4), None, NoticeCount::new(0));
        let path = path.as_path();
        let (answered, answer) = mpsc::channel();

        let notice = thread::scope(|scope| {
            // `feedback off` holds the state while it records the preference.
            let off = LockedStateFile::open(path).expect("feedback off locks the state");
            scope.spawn(move || {
                answered
                    .send(notice_after_run(path, terminal(), now(), Rendering::Plain))
                    .expect("the test still listens");
            });

            // A run that waited for the lock would not answer while `feedback off` holds it.
            let notice = answer.recv_timeout(Duration::from_secs(5));
            off.save(&turned_off).expect("feedback off saves");
            drop(off);
            notice
        });

        assert_eq!(notice, Ok(None));
        assert_eq!(readable(path), turned_off);
    }

    #[cfg(unix)]
    #[test]
    fn a_state_folder_that_cannot_be_written_shows_nothing() {
        let (folder, _path) = state_file();
        let read_only = folder.path().join("read-only");
        create_dir(&read_only).expect("the folder is created");
        set_permissions(&read_only, Permissions::from_mode(0o555)).expect("the folder is made read-only");
        let path = read_only.join("feedback-notices.json");
        LockedStateFile::open(&path).expect_err("a read-only folder refuses the lock file");

        assert_eq!(notice_after_run(&path, terminal(), now(), Rendering::Plain), None);
        assert!(!path.exists());
    }
}
