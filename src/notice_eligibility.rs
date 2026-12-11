//! Which finished commands may end with a feedback notice.

use crate::{
    cli::{Commands, map::MapArgs},
    schedule_build::schedule_from_args,
    shutdown::StopSignal,
};
use std::process::ExitCode;

/// Whether a command, once it has ended, may end with a feedback notice, and whether its run is
/// counted toward one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeEligibility {
    /// A person ran a short command, it finished what it was asked to do, and they are reading its
    /// result.
    Eligible,
    /// The command is long-running, interactive, or produces output meant to be copied or used
    /// elsewhere, so a notice would be in the way; or it failed or was stopped, so it is no run to
    /// count.
    Ineligible,
}

/// Whether `command`, which ended with `code` after `stop`, may end with a feedback notice.
///
/// Only a command that may end with one, that exited with success, and that no stop signal cut short
/// is eligible. A stopped command exits with success, since a stop is no failure, yet it did not do
/// what it was asked to do, so it is neither counted nor followed by a notice.
#[must_use]
pub fn notice_eligibility(command: &Commands, code: ExitCode, stop: StopSignal) -> NoticeEligibility {
    match (command_eligibility(command), ending_eligibility(code, stop)) {
        (NoticeEligibility::Eligible, NoticeEligibility::Eligible) => NoticeEligibility::Eligible,
        (NoticeEligibility::Eligible, NoticeEligibility::Ineligible)
        | (NoticeEligibility::Ineligible, NoticeEligibility::Eligible | NoticeEligibility::Ineligible) => NoticeEligibility::Ineligible,
    }
}

/// Whether `command` may end with a feedback notice, whatever its ending.
///
/// Every command is named, with no catch-all, so a new command cannot be added without deciding.
/// The terminal interfaces are left alone because a person leaving one expects a clean prompt, the
/// bug report because its output is pasted into reports, the reference generator because it is a
/// maintainer tool, and `feedback` itself because it is where notices are managed.
fn command_eligibility(command: &Commands) -> NoticeEligibility {
    match command {
        Commands::Map(args) => map_eligibility(args),
        Commands::Sdm(_)
        | Commands::Mapping(_)
        | Commands::Schema(_)
        | Commands::Manifest(_)
        | Commands::Config(_)
        | Commands::Profile { .. }
        | Commands::SensorThings(_)
        | Commands::NgsiV2(_) => NoticeEligibility::Eligible,
        Commands::Explorer { .. } | Commands::Wizard { .. } | Commands::Bugreport | Commands::Feedback(_) | Commands::Markdown => NoticeEligibility::Ineligible,
    }
}

/// Whether a `map` run may end with a notice: only a single run described on the command line.
///
/// A scheduled run is long-running. A manifest run keeps its schedule in the file and usually
/// describes a deployed pipeline, so it is treated as automation.
fn map_eligibility(args: &MapArgs) -> NoticeEligibility {
    match (&args.manifest, schedule_from_args(&args.schedule)) {
        (None, None) => NoticeEligibility::Eligible,
        (Some(_), _) | (None, Some(_)) => NoticeEligibility::Ineligible,
    }
}

/// Whether a command that exited with `code` after `stop` finished what it was asked to do.
fn ending_eligibility(code: ExitCode, stop: StopSignal) -> NoticeEligibility {
    match stop {
        StopSignal::NotReceived if code == ExitCode::SUCCESS => NoticeEligibility::Eligible,
        StopSignal::NotReceived | StopSignal::Received => NoticeEligibility::Ineligible,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        cli::{Cli, Commands},
        notice_eligibility::{NoticeEligibility, notice_eligibility},
        shutdown::StopSignal,
    };
    use clap::Parser;
    use pretty_assertions::assert_eq;
    use std::process::ExitCode;

    /// The command `arguments` parse into.
    fn command(arguments: &[&str]) -> Commands {
        Cli::try_parse_from(arguments).expect("the arguments must parse").command
    }

    /// Whether the command `arguments` parse into may end with a notice once it has succeeded.
    fn eligibility(arguments: &[&str]) -> NoticeEligibility {
        notice_eligibility(&command(arguments), ExitCode::SUCCESS, StopSignal::NotReceived)
    }

    /// A single run described on the command line, the kind of `map` run that may end with a
    /// notice.
    const INLINE_MAP: [&str; 6] = ["cassiopeia", "map", "-i", "in.csv", "-m", "mapping.json5"];

    #[test]
    fn a_single_inline_map_run_may_end_with_a_notice() {
        assert_eq!(eligibility(&INLINE_MAP), NoticeEligibility::Eligible);
    }

    #[test]
    fn a_single_inline_map_run_stopped_by_a_signal_never_ends_with_a_notice() {
        assert_eq!(
            notice_eligibility(&command(&INLINE_MAP), ExitCode::SUCCESS, StopSignal::Received),
            NoticeEligibility::Ineligible
        );
    }

    #[test]
    fn a_short_command_stopped_by_a_signal_never_ends_with_a_notice() {
        assert_eq!(
            notice_eligibility(
                &command(&["cassiopeia", "sensorthings", "readings", "https://example.org/v1.1"]),
                ExitCode::SUCCESS,
                StopSignal::Received
            ),
            NoticeEligibility::Ineligible
        );
    }

    #[test]
    fn a_command_that_exits_with_failure_never_ends_with_a_notice() {
        assert_eq!(
            notice_eligibility(
                &command(&["cassiopeia", "mapping", "migrate", "mapping.json5", "--check"]),
                ExitCode::FAILURE,
                StopSignal::NotReceived
            ),
            NoticeEligibility::Ineligible
        );
    }

    #[test]
    fn a_scheduled_map_run_never_ends_with_a_notice() {
        assert_eq!(
            eligibility(&["cassiopeia", "map", "-i", "in.csv", "-m", "mapping.json5", "--every", "30s"]),
            NoticeEligibility::Ineligible
        );
    }

    #[test]
    fn a_manifest_map_run_never_ends_with_a_notice() {
        assert_eq!(eligibility(&["cassiopeia", "map", "--manifest", "run.json5"]), NoticeEligibility::Ineligible);
    }

    #[test]
    fn short_one_shot_commands_may_end_with_a_notice() {
        assert_eq!(eligibility(&["cassiopeia", "sdm", "list"]), NoticeEligibility::Eligible);
        assert_eq!(eligibility(&["cassiopeia", "profile", "in.csv"]), NoticeEligibility::Eligible);
        assert_eq!(
            eligibility(&["cassiopeia", "mapping", "convert", "mapping.json5", "--output", "mapping.json"]),
            NoticeEligibility::Eligible
        );
    }

    #[test]
    fn the_terminal_interfaces_never_end_with_a_notice() {
        assert_eq!(eligibility(&["cassiopeia", "explorer"]), NoticeEligibility::Ineligible);
        assert_eq!(eligibility(&["cassiopeia", "wizard"]), NoticeEligibility::Ineligible);
    }

    #[test]
    fn the_bug_report_reference_generator_and_feedback_command_never_end_with_a_notice() {
        assert_eq!(eligibility(&["cassiopeia", "bugreport"]), NoticeEligibility::Ineligible);
        assert_eq!(eligibility(&["cassiopeia", "markdown"]), NoticeEligibility::Ineligible);
        assert_eq!(eligibility(&["cassiopeia", "feedback", "status"]), NoticeEligibility::Ineligible);
    }
}
