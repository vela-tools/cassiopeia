//! Which commands may end with a feedback notice.

use crate::{
    cli::{Commands, map::MapArgs},
    schedule_build::schedule_from_args,
};

/// Whether a command, once it has succeeded, may end with a feedback notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeEligibility {
    /// A person ran a short command and is reading its result.
    Eligible,
    /// The command is long-running, interactive, or produces output meant to be copied or used
    /// elsewhere, so a notice would be in the way.
    Ineligible,
}

/// Whether `command` may end with a feedback notice.
///
/// Every command is named, with no catch-all, so a new command cannot be added without deciding.
/// The terminal interfaces are left alone because a person leaving one expects a clean prompt, the
/// bug report because its output is pasted into reports, the reference generator because it is a
/// maintainer tool, and `feedback` itself because it is where notices are managed.
#[must_use]
pub fn notice_eligibility(command: &Commands) -> NoticeEligibility {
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

#[cfg(test)]
mod tests {
    use crate::{
        cli::Cli,
        notice_eligibility::{NoticeEligibility, notice_eligibility},
    };
    use clap::Parser;
    use pretty_assertions::assert_eq;

    fn eligibility(arguments: &[&str]) -> NoticeEligibility {
        notice_eligibility(&Cli::try_parse_from(arguments).expect("the arguments must parse").command)
    }

    #[test]
    fn a_single_inline_map_run_may_end_with_a_notice() {
        assert_eq!(
            eligibility(&["cassiopeia", "map", "-i", "in.csv", "-m", "mapping.json5"]),
            NoticeEligibility::Eligible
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
