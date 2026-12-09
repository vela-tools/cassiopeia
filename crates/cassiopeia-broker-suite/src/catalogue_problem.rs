//! A problem the check of the catalogue finds.

use crate::{catalogue::SnapshotKind, format_error::FormatError, scenario_id::ScenarioId, service::Service};
use std::path::PathBuf;
use thiserror::Error;

/// A problem of the catalogue.
#[derive(Debug, Error)]
pub(crate) enum CatalogueProblem {
    /// Two folders hold the same scenario.
    #[error("{id} is held by two folders")]
    Duplicate {
        /// The scenario.
        id: ScenarioId,
    },
    /// A scenario of the list is in no folder.
    #[error("{id} is in the list of the suite's scenarios and in no folder")]
    Missing {
        /// The scenario.
        id: ScenarioId,
    },
    /// A scenario's folder is not named after it, or is not in its family's folder.
    #[error("{id} is in the folder `{folder}`, not one of its family named after it")]
    Misplaced {
        /// The scenario.
        id: ScenarioId,
        /// The folder's name.
        folder: String,
    },
    /// A scenario has no run.
    #[error("{id} has no run")]
    NoRun {
        /// The scenario.
        id: ScenarioId,
    },
    /// A scenario selects a stack by a name no stack has, so it runs nowhere.
    #[error("{id} selects the stack `{stack}`, which has no descriptor")]
    UnknownStack {
        /// The scenario.
        id: ScenarioId,
        /// The name selected.
        stack: String,
    },
    /// A file a scenario names is missing or does not parse.
    #[error("{id}: {problem}")]
    File {
        /// The scenario.
        id: ScenarioId,
        /// What is wrong with the file.
        #[source]
        problem: FormatError,
    },
    /// A command's run expects its exit status alone.
    #[error("{id}, run {run}: a command's run must assert something beyond its exit status")]
    ExitAlone {
        /// The scenario.
        id: ScenarioId,
        /// The run, from 1.
        run: usize,
    },
    /// A script a `mongo` step names is not there.
    #[error("{id} names the script `{}`, which is not there", path.display())]
    ScriptMissing {
        /// The scenario.
        id: ScenarioId,
        /// The script.
        path: PathBuf,
    },
    /// A run expects journalled requests without going through the recorder.
    #[error("{id}, run {run}: only a run `via: \"recorder\"` has requests journalled")]
    RequestsWithoutRecorder {
        /// The scenario.
        id: ScenarioId,
        /// The run, from 1.
        run: usize,
    },
    /// A run's exit status is the retry rule's, and no step of its `while` restarts Orion.
    #[error("{id}, run {run}: `exit: \"by-retry-rule\"` needs a `restart: \"orion\"` step in the run's `while`")]
    RetryRuleWithoutRestart {
        /// The scenario.
        id: ScenarioId,
        /// The run, from 1.
        run: usize,
    },
    /// A scenario restarts a service without running alone, which would fail every trial beside it.
    #[error("{id} restarts a service, so it runs alone: `serial: true`")]
    RestartNotSerial {
        /// The scenario.
        id: ScenarioId,
    },
    /// A run expects the ids written by a command it expects to fail, which writes nothing.
    #[error("{id}, run {run}: a run that expects a non-zero exit status expects no `ids`")]
    IdsOfFailingRun {
        /// The scenario.
        id: ScenarioId,
        /// The run, from 1.
        run: usize,
    },
    /// A run goes through a service the scenario does not name.
    #[error("{id} reads through the {service}, which its `services` do not name")]
    ServiceUnnamed {
        /// The scenario.
        id: ScenarioId,
        /// The service.
        service: Service,
    },
    /// A request's run expects what only a command has.
    #[error("{id}, run {run}: a request's run expects only `requests` and `provider`")]
    RequestExpectsCommand {
        /// The scenario.
        id: ScenarioId,
        /// The run, from 1.
        run: usize,
    },
    /// A run compares with a scenario that keeps no such snapshot.
    #[error("{id} compares with the {kind} of {other}, which keeps no snapshot of them")]
    NothingToCompare {
        /// The scenario.
        id: ScenarioId,
        /// The scenario compared with.
        other: ScenarioId,
        /// What is compared.
        kind: SnapshotKind,
    },
    /// A snapshot file no scenario names on any stack.
    #[error("{id}: `{}` is named by no run on any stack the scenario runs on", path.display())]
    Unreferenced {
        /// The scenario.
        id: ScenarioId,
        /// The snapshot file.
        path: PathBuf,
    },
    /// A stack's compose file does not name its descriptor's project.
    #[error("the compose file of {stack} does not name the project its descriptor names, as a line `name: <project>`")]
    ProjectUnnamed {
        /// The stack.
        stack: String,
    },
}
