//! Steps run on other threads while a command runs, such as a registration made once the read has
//! asked for its third page, and what they wait for before they start.

use crate::{
    harness_error::HarnessError,
    load::Loader,
    recorder::journalled,
    request_expectation::UrlPattern,
    signal::SignalSend,
    span::Span,
    step::Step,
    trial_failure::TrialCause,
};
use derive_more::Display;
use serde::Deserialize;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread::{scope, sleep},
    time::{Duration, Instant},
};

/// How often a wait checks whether the command has ended, or the recorder has journalled enough.
const POLL: Duration = Duration::from_millis(100);

/// What steps, or a signal, wait for before they start, worded for the failure of a wait the command
/// ended before.
#[derive(Debug, Clone, PartialEq, Deserialize, Display)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Start {
    /// A span after the command started.
    #[display("{:?} after the command started", _0.duration())]
    After(Span),
    /// The recorder has journalled this many requests of the trial whose path and query match.
    #[display("{} journalled requests matching `{}`", _0.count, _0.url)]
    Recorded(RecordedCount),
}

/// How a wait for a start ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartOutcome {
    /// The start came while the command ran.
    Came,
    /// The command ended first.
    CommandEnded,
}

/// Whether the command runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommandState {
    /// It runs.
    Running,
    /// It has ended.
    Ended,
}

impl From<CommandState> for StartOutcome {
    // A start waited for while the command runs has come; no derive maps one enum onto another.
    fn from(state: CommandState) -> StartOutcome {
        match state {
            CommandState::Running => StartOutcome::Came,
            CommandState::Ended => StartOutcome::CommandEnded,
        }
    }
}

impl Start {
    /// Waits until the start comes, or the command ends.
    pub(crate) fn wait(&self, loader: &Loader<'_>, running: &AtomicBool) -> Result<StartOutcome, HarnessError> {
        match self {
            Start::After(span) => Ok(wait_while_running(span.duration(), running).into()),
            Start::Recorded(recorded) => loop {
                let journal = journalled(loader.client, Some(loader.tenant))?;
                if journal.iter().filter(|event| recorded.url.matches(&event.request.url)).count() >= recorded.count {
                    return Ok(command_state(running).into());
                }
                if command_state(running) == CommandState::Ended {
                    return Ok(StartOutcome::CommandEnded);
                }
                sleep(POLL);
            },
        }
    }

    /// The failure of what waited for the start when the command ended before it.
    pub(crate) fn never_came(&self) -> TrialCause {
        HarnessError::ConcurrentNeverStarted { condition: self.to_string() }.into()
    }
}

/// A number of journalled requests whose path and query match a pattern.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct RecordedCount {
    /// What the path and query match.
    pub(crate) url: UrlPattern,
    /// How many such requests start the steps.
    pub(crate) count: usize,
}

/// Steps run while a command runs: once their start comes, and again every `every` until the
/// command ends when it is given, or until `lasting` has passed since their start, whichever comes
/// first.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ConcurrentSteps {
    /// What the steps wait for.
    pub(crate) start: Start,
    /// The interval at which the steps run again while the command runs.
    #[serde(default)]
    pub(crate) every: Option<Span>,
    /// How long after their start the steps stop running again, so a command can go on after them.
    #[serde(default)]
    pub(crate) lasting: Option<Span>,
    /// The steps, in order.
    pub(crate) steps: Vec<Step>,
}

/// Runs each of `concurrent`, and `signal` when there is one, on a thread of its own until the
/// command of the process `pid` ends, which `running` turns false.
pub(crate) fn run_beside(
    concurrent: &[ConcurrentSteps],
    signal: Option<&SignalSend>,
    loader: &Loader<'_>,
    pid: u32,
    running: &AtomicBool,
) -> Result<(), TrialCause> {
    scope(|threads| {
        let steps = concurrent.iter().map(|steps| threads.spawn(|| steps.run(loader, running)));
        let signal = signal.map(|signal| threads.spawn(move || signal.run(loader, pid, running)));
        let handles: Vec<_> = steps.chain(signal).collect();
        handles
            .into_iter()
            .try_for_each(|handle| handle.join().unwrap_or_else(|_| Err(HarnessError::ConcurrentPanicked.into())))
    })
}

impl ConcurrentSteps {
    /// Waits for the start, then runs the steps, once or every `every` while the command runs and
    /// `lasting` has not passed.
    fn run(&self, loader: &Loader<'_>, running: &AtomicBool) -> Result<(), TrialCause> {
        if self.start.wait(loader, running)? == StartOutcome::CommandEnded {
            return Err(self.start.never_came());
        }
        let started = Instant::now();
        loop {
            for step in &self.steps {
                loader.apply(step)?;
            }
            let Some(every) = self.every else { return Ok(()) };
            let lasts = self.lasting.is_none_or(|lasting| started.elapsed() + every.duration() < lasting.duration());
            if !lasts || wait_while_running(every.duration(), running) == CommandState::Ended {
                return Ok(());
            }
        }
    }
}

/// Waits `duration`, or less when the command ends first; whether the command still runs then.
fn wait_while_running(duration: Duration, running: &AtomicBool) -> CommandState {
    let until = Instant::now() + duration;
    while Instant::now() < until {
        if command_state(running) == CommandState::Ended {
            return CommandState::Ended;
        }
        sleep(POLL.min(until.saturating_duration_since(Instant::now())));
    }
    command_state(running)
}

/// Whether the command runs, which `running` says until the command ends.
pub(crate) fn command_state(running: &AtomicBool) -> CommandState {
    if running.load(Ordering::SeqCst) {
        CommandState::Running
    } else {
        CommandState::Ended
    }
}
