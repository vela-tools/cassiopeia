//! Steps run on other threads while a command runs, such as a registration made once the read has
//! asked for its third page.

use crate::{
    harness_error::HarnessError,
    load::Loader,
    recorder::journalled,
    request_expectation::UrlPattern,
    span::Span,
    step::Step,
    trial_failure::TrialCause,
};
use serde::Deserialize;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread::{scope, sleep},
    time::{Duration, Instant},
};

/// How often a wait checks whether the command has ended, or the recorder has journalled enough.
const POLL: Duration = Duration::from_millis(100);

/// What the steps wait for before they start.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Start {
    /// A span after the command started.
    After(Span),
    /// The recorder has journalled this many requests of the trial whose path and query match.
    Recorded(RecordedCount),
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
/// command ends when it is given.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ConcurrentSteps {
    /// What the steps wait for.
    pub(crate) start: Start,
    /// The interval at which the steps run again while the command runs.
    #[serde(default)]
    pub(crate) every: Option<Span>,
    /// The steps, in order.
    pub(crate) steps: Vec<Step>,
}

/// Runs each of `concurrent` on a thread of its own until the command ends, which `running` turns
/// false.
pub(crate) fn run_beside(concurrent: &[ConcurrentSteps], loader: &Loader<'_>, running: &AtomicBool) -> Result<(), TrialCause> {
    scope(|threads| {
        let handles: Vec<_> = concurrent.iter().map(|steps| threads.spawn(|| steps.run(loader, running))).collect();
        handles
            .into_iter()
            .try_for_each(|handle| handle.join().unwrap_or_else(|_| Err(HarnessError::ConcurrentPanicked.into())))
    })
}

impl ConcurrentSteps {
    /// Waits for the start, then runs the steps, once or every `every` while the command runs.
    fn run(&self, loader: &Loader<'_>, running: &AtomicBool) -> Result<(), TrialCause> {
        self.wait_for_start(loader, running)?;
        loop {
            for step in &self.steps {
                loader.apply(step)?;
            }
            let Some(every) = self.every else { return Ok(()) };
            if !wait_while_running(every.duration(), running) {
                return Ok(());
            }
        }
    }

    /// Waits until the start comes, or fails when the command ends before it.
    fn wait_for_start(&self, loader: &Loader<'_>, running: &AtomicBool) -> Result<(), TrialCause> {
        let started = match &self.start {
            Start::After(span) => wait_while_running(span.duration(), running),
            Start::Recorded(recorded) => loop {
                let journal = journalled(loader.client, Some(loader.tenant))?;
                if journal.iter().filter(|event| recorded.url.matches(&event.request.url)).count() >= recorded.count {
                    break true;
                }
                if !running.load(Ordering::SeqCst) {
                    break false;
                }
                sleep(POLL);
            },
        };
        if started {
            Ok(())
        } else {
            Err(HarnessError::ConcurrentNeverStarted {
                condition: match &self.start {
                    Start::After(span) => format!("{:?} after the command started", span.duration()),
                    Start::Recorded(recorded) => format!("{} journalled requests matching `{}`", recorded.count, recorded.url),
                },
            }
            .into())
        }
    }
}

/// Waits `duration`, or less when the command ends first; whether the command still runs.
fn wait_while_running(duration: Duration, running: &AtomicBool) -> bool {
    let until = Instant::now() + duration;
    while Instant::now() < until {
        if !running.load(Ordering::SeqCst) {
            return false;
        }
        sleep(POLL.min(until.saturating_duration_since(Instant::now())));
    }
    running.load(Ordering::SeqCst)
}
