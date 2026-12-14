//! The report `cassiopeia feedback status` prints.

use crate::feedback::{FeedbackStatus, StateReading};
use cassiopeia_feedback_notice::{
    decision::Decision,
    environment::{EnvironmentOptOut, NoticeEnvironment, OPT_OUT_VARIABLE},
    schedule::FIRST_NOTICE_AFTER_RUNS,
    state::NoticeState,
};
use cassiopeia_terminal_style::{
    field::field,
    paint::{join, paint},
    palette::{HIGHLIGHT, PRIMARY},
    rendering::Rendering,
};
use std::path::Path;

/// What the next-notice line says while the state file is damaged.
const DAMAGED_NEXT_NOTICE: &str = "held back until cassiopeia feedback on or off replaces the state file";

/// Renders the status of feedback notices: an identity line with the stored preference, a line of
/// counts, the environment's opt-out, whether a notice is due or the first reason it is held back,
/// and the state file's path.
///
/// A damaged state file has no preference or counts to show: the identity line says it is damaged,
/// the next-notice line names the commands that replace it, and a last line says what is wrong with
/// it.
///
/// This is the only place the schedule is made visible. Parameterized over [`Rendering`] so both
/// the colored and plain forms are testable without a terminal.
#[must_use]
pub fn render_feedback_status(status: &FeedbackStatus, state_file: &Path, rendering: Rendering) -> String {
    let environment = field("environment", &environment_text(status.environment()), rendering);
    let state_file = field("state file", &state_file.display().to_string(), rendering);

    match status.reading() {
        StateReading::Readable { state, decision } => [
            identity(&state.preference().to_string(), rendering),
            counts(state, rendering),
            environment,
            field("next notice", &next_notice(*decision), rendering),
            state_file,
        ]
        .join("\n"),
        StateReading::Damaged(reason) => [
            identity("damaged", rendering),
            environment,
            field("next notice", DAMAGED_NEXT_NOTICE, rendering),
            state_file,
            field("problem", &reason.to_string(), rendering),
        ]
        .join("\n"),
    }
}

/// The identity line: what notices are, then `condition`, the stored preference or the damage.
fn identity(condition: &str, rendering: Rendering) -> String {
    join(
        &[paint(PRIMARY, "feedback notices", rendering), paint(HIGHLIGHT, condition, rendering)],
        rendering,
    )
}

/// The line of counts a readable `state` keeps.
fn counts(state: &NoticeState, rendering: Rendering) -> String {
    let last_shown = state.last_shown().map_or_else(|| "never".to_owned(), |at| at.format("%Y-%m-%d").to_string());
    join(
        &[
            field("runs", &format!("{} of {FIRST_NOTICE_AFTER_RUNS}", state.runs_completed()), rendering),
            field("last shown", &last_shown, rendering),
            field("notices shown", &state.notices_shown().to_string(), rendering),
        ],
        rendering,
    )
}

/// Whether `environment` turns notices off, and with what.
fn environment_text(environment: NoticeEnvironment) -> String {
    match environment.opt_out() {
        EnvironmentOptOut::NotRequested => "notices allowed".to_owned(),
        EnvironmentOptOut::Requested => format!("turned off by {OPT_OUT_VARIABLE}"),
    }
}

/// Whether the next notice is due, or the first reason `decision` holds it back.
fn next_notice(decision: Decision) -> String {
    match decision {
        Decision::Show(_) => "due".to_owned(),
        Decision::Suppressed(reason) => format!("held back, {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use crate::{feedback::feedback_status, feedback_status_report::render_feedback_status};
    use cassiopeia_console_audience::{ci_presence::CiPresence, stderr_kind::StderrKind, term_kind::TermKind};
    use cassiopeia_feedback_notice::{
        environment::{EnvironmentOptOut, NoticeEnvironment},
        locked_state_file::LockedStateFile,
        notice_count::NoticeCount,
        preference::Preference,
        run_count::RunCount,
        state::NoticeState,
    };
    use cassiopeia_terminal_style::rendering::Rendering;
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;
    use std::fs::write;
    use tempfile::tempdir;

    const ESCAPE: char = '\u{1b}';

    fn now() -> DateTime<Utc> {
        "2026-12-07T09:00:00Z".parse().expect("the test instant must be an RFC 3339 time")
    }

    fn terminal(opt_out: EnvironmentOptOut) -> NoticeEnvironment {
        NoticeEnvironment::new(StderrKind::Terminal, CiPresence::Absent, TermKind::Capable, opt_out)
    }

    #[test]
    fn a_fresh_installation_reports_enabled_no_runs_never_shown_and_too_few_runs() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        let status = feedback_status(&path, terminal(EnvironmentOptOut::NotRequested), now()).expect("the status reads");

        assert_eq!(
            render_feedback_status(&status, &path, Rendering::Plain),
            format!(
                "feedback notices \u{b7} enabled\nruns 0 of 5 \u{b7} last shown never \u{b7} notices shown 0\nenvironment notices allowed\nnext notice held back, too few runs\nstate file {}",
                path.display()
            )
        );
    }

    #[test]
    fn the_environment_opt_out_is_named_with_its_variable() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        let status = feedback_status(&path, terminal(EnvironmentOptOut::Requested), now()).expect("the status reads");
        let rendered = render_feedback_status(&status, &path, Rendering::Plain);

        assert!(rendered.contains("environment turned off by CASSIOPEIA_FEEDBACK_NOTICES"), "{rendered}");
        assert!(rendered.contains("next notice held back, turned off by the environment"), "{rendered}");
    }

    #[test]
    fn a_due_notice_and_its_last_showing_are_reported() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        let last_shown = "2026-11-01T09:00:00Z".parse().expect("the test instant must be an RFC 3339 time");
        LockedStateFile::open(&path)
            .and_then(|held| held.save(&NoticeState::new(Preference::Enabled, RunCount::new(5), Some(last_shown), NoticeCount::new(2))))
            .expect("the state saves");
        let status = feedback_status(&path, terminal(EnvironmentOptOut::NotRequested), now()).expect("the status reads");
        let rendered = render_feedback_status(&status, &path, Rendering::Plain);

        assert!(
            rendered.contains("runs 5 of 5 \u{b7} last shown 2026-11-01 \u{b7} notices shown 2"),
            "{rendered}"
        );
        assert!(rendered.contains("next notice due"), "{rendered}");
    }

    #[test]
    fn a_damaged_state_file_is_reported_with_its_problem_and_the_commands_that_replace_it() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        write(&path, "{ not json").expect("the damaged file is written");
        let problem = serde_json::from_str::<NoticeState>("{ not json").expect_err("the text is no state");
        let status = feedback_status(&path, terminal(EnvironmentOptOut::NotRequested), now()).expect("the status reads");

        assert_eq!(
            render_feedback_status(&status, &path, Rendering::Plain),
            format!(
                "feedback notices \u{b7} damaged\nenvironment notices allowed\nnext notice held back until cassiopeia feedback on or off replaces the state file\nstate file {}\nproblem {problem}",
                path.display()
            )
        );
    }

    #[test]
    fn a_colored_report_carries_escape_codes_and_a_plain_one_does_not() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        let status = feedback_status(&path, terminal(EnvironmentOptOut::NotRequested), now()).expect("the status reads");

        assert!(render_feedback_status(&status, &path, Rendering::Colored).contains(ESCAPE));
        assert!(!render_feedback_status(&status, &path, Rendering::Plain).contains(ESCAPE));
    }
}
