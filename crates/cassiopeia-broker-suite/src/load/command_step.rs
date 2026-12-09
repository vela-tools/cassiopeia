//! A command of the binary run as a step, beside the run's own command or before it.

use crate::{
    command::{CassiopeiaBinary, LogName, run_command},
    expectation::missing_text,
    load::Loader,
    mismatch::{Mismatch, OutputStream},
    normalisation::Normalisation,
    step::CommandStep,
    trial_failure::TrialCause,
};
use std::sync::atomic::{AtomicUsize, Ordering};

/// What a command step runs with: the binary, the trial's replacements its standard error is
/// compared after, and how many command steps the trial has run, which names the files each logs to.
#[derive(Debug)]
pub(crate) struct CommandSteps<'t> {
    /// The binary under test.
    pub(crate) binary: &'t CassiopeiaBinary,
    /// The trial's replacements.
    pub(crate) normalisation: &'t Normalisation,
    /// How many command steps the trial has run.
    pub(crate) count: AtomicUsize,
}

/// Runs the step's command in the trial's folder and environment, logged as `step-<n>.*`, and checks
/// the status it ended with and what its standard error holds once normalised.
pub(super) fn run_checked(loader: &Loader<'_>, step: &CommandStep) -> Result<(), TrialCause> {
    let commands = loader.commands;
    let number = commands.count.fetch_add(1, Ordering::SeqCst) + 1;
    let arguments: Vec<String> = step.arguments.iter().map(|argument| loader.placeholders.expand(argument)).collect();
    let outcome = run_command(commands.binary, &arguments, loader.trial_folder, LogName::Step(number), |_, _| Ok(()))?;
    if outcome.status != Some(step.exit) {
        return Err(Mismatch::StepExit {
            command: arguments.join(" "),
            expected: step.exit,
            found: outcome.status_text(),
        }
        .into());
    }
    let printed = commands.normalisation.text(&outcome.stderr);
    match missing_text(&step.stderr, &printed) {
        Some(text) => Err(Mismatch::TextMissing {
            stream: OutputStream::Stderr,
            // The failure outlives the step it quotes.
            text: text.clone(),
        }
        .into()),
        None => Ok(()),
    }
}
