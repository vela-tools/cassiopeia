//! A trial's failure, with what a reader needs to find it again.

use crate::{harness_error::HarnessError, mismatch::Mismatch, scenario_id::ScenarioId};
use std::{fmt, path::PathBuf};
use thiserror::Error;

/// Why a trial failed.
#[derive(Debug, Error)]
pub(crate) enum TrialCause {
    /// The harness could not carry it out.
    #[error(transparent)]
    Harness(#[from] HarnessError),
    /// It found something other than its scenario expects.
    #[error(transparent)]
    Mismatch(#[from] Mismatch),
}

/// Where in a trial a failure happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TrialStage {
    /// Before the scenario's own steps: the trial's folder, its tenant, the services it needs.
    Preparation,
    /// A load step, numbered from 1.
    Load(usize),
    /// A run, numbered from 1, with its command or request as written.
    Run(usize, String),
}

impl fmt::Display for TrialStage {
    // Each stage is worded for the failure message, which no derive can word.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TrialStage::Preparation => formatter.write_str("preparing the trial"),
            TrialStage::Load(number) => write!(formatter, "load step {number}"),
            TrialStage::Run(number, action) => write!(formatter, "run {number}, `{action}`"),
        }
    }
}

/// A trial's failure: the scenario, where it failed, why, and the folder that keeps what it wrote.
#[derive(Debug, Error)]
#[error("{scenario}, {stage}: {cause}\nthe trial's folder: {}", folder.display())]
pub(crate) struct TrialFailure {
    /// The scenario.
    pub(crate) scenario: ScenarioId,
    /// Where it failed.
    pub(crate) stage: TrialStage,
    /// Why.
    #[source]
    pub(crate) cause: TrialCause,
    /// The trial's folder.
    pub(crate) folder: PathBuf,
}
