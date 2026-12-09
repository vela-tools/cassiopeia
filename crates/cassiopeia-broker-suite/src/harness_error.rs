//! Why the harness could not carry out a trial, as opposed to a trial that ran and found something
//! other than it expected.

use crate::{
    catalogue::SnapshotKind,
    format_error::{Document, FormatError},
    ngsi_entity::NgsiEntityError,
    scenario_id::ScenarioId,
    service::Service,
    service_ports::PortError,
    signal::{SignalError, SignalName},
    stack::ComposeProject,
    tenant::TenantError,
};
use std::{io, path::PathBuf, process::ExitStatus, time::Duration};
use thiserror::Error;

/// What the harness was doing with a file or folder when it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "lowercase")]
pub(crate) enum IoAction {
    /// Reading it.
    Read,
    /// Writing it.
    Write,
    /// Creating it.
    Create,
    /// Removing it.
    Remove,
}

/// Why the harness could not carry out a trial.
#[derive(Debug, Error)]
pub(crate) enum HarnessError {
    /// An environment variable the trial needs is not set.
    #[error("the environment variable `{variable}` is not set: {purpose}")]
    Environment {
        /// The variable.
        variable: &'static str,
        /// What it names.
        purpose: &'static str,
    },
    /// The binary `CASSIOPEIA_BIN` names cannot be run.
    #[error("`CASSIOPEIA_BIN` names `{}`, which is no absolute path of a file", path.display())]
    Binary {
        /// The path named.
        path: PathBuf,
    },
    /// A port variable holds no port.
    #[error(transparent)]
    Port(#[from] PortError),
    /// A file or folder of the trial could not be used.
    #[error("could not {action} `{}`", path.display())]
    Io {
        /// What was being done.
        action: IoAction,
        /// The file or folder.
        path: PathBuf,
        /// Why it failed.
        #[source]
        source: io::Error,
    },
    /// A file of the suite could not be read.
    #[error(transparent)]
    Format(#[from] FormatError),
    /// The HTTP client could not be built.
    #[error("the harness's HTTP client could not be built")]
    Client {
        /// Why.
        #[source]
        source: reqwest::Error,
    },
    /// A request of the harness got no answer.
    #[error("`{url}` did not answer")]
    Http {
        /// The URL asked.
        url: String,
        /// Why.
        #[source]
        source: reqwest::Error,
    },
    /// A request of the harness was refused.
    #[error("{what}: `{url}` answered {status}: {body}")]
    Refused {
        /// What the request was for.
        what: String,
        /// The URL asked.
        url: String,
        /// The status.
        status: u16,
        /// The body.
        body: String,
    },
    /// An answer the harness reads as JSON is none.
    #[error("`{url}` answered with no JSON")]
    AnswerJson {
        /// The URL asked.
        url: String,
        /// Why.
        #[source]
        source: serde_json::Error,
    },
    /// A command could not be started.
    #[error("`{program}` could not be started")]
    Spawn {
        /// The program.
        program: String,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// A tenant a step names is no tenant.
    #[error(transparent)]
    Tenant(#[from] TenantError),
    /// A generated entity has no text id or type.
    #[error("dataset `{dataset}` generates an entity that is none")]
    Generated {
        /// The dataset.
        dataset: String,
        /// Why.
        #[source]
        source: NgsiEntityError,
    },
    /// A step asks for something its dataset does not offer.
    #[error("{step} cannot use the dataset `{dataset}`: {reason}")]
    DatasetUse {
        /// The step.
        step: &'static str,
        /// The dataset.
        dataset: String,
        /// Why not.
        reason: &'static str,
    },
    /// A file written as JSON5 is not.
    #[error("`{}` is no {document} once its placeholders are expanded", path.display())]
    Json5 {
        /// The file.
        path: PathBuf,
        /// What it should be.
        document: Document,
        /// Why it is not.
        #[source]
        source: serde_json5::Error,
    },
    /// A manifest's member cannot be set, since its parent is not there.
    #[error("the manifest `{}` has no object or array at the parent of `{pointer}`", path.display())]
    Pointer {
        /// The manifest written.
        path: PathBuf,
        /// The pointer set.
        pointer: String,
    },
    /// A file the harness writes as JSON could not be serialised.
    #[error("`{}` could not be written as JSON", path.display())]
    JsonWrite {
        /// The file.
        path: PathBuf,
        /// Why.
        #[source]
        source: serde_json::Error,
    },
    /// An output file of the binary is no JSON.
    #[error("`{}` is no JSON file of entities", path.display())]
    OutputJson {
        /// The file.
        path: PathBuf,
        /// Why.
        #[source]
        source: serde_json::Error,
    },
    /// A file a command wrote into a folder of the trial is no JSON5 document.
    #[error("`{}` is no JSON5 document", path.display())]
    WrittenDocument {
        /// The file.
        path: PathBuf,
        /// Why.
        #[source]
        source: serde_json5::Error,
    },
    /// The broker served an entity without a text `id` or `type` to the harness.
    #[error("`{url}` served an entity without a text `id` and `type`")]
    EntityKey {
        /// The URL asked.
        url: String,
    },
    /// A snapshot cannot be read.
    #[error("the snapshot `{}` cannot be read: {reason}", path.display())]
    Snapshot {
        /// The snapshot file.
        path: PathBuf,
        /// Why, as `insta` words it.
        reason: String,
    },
    /// A snapshot holds no JSON.
    #[error("the snapshot `{}` holds no JSON", path.display())]
    SnapshotJson {
        /// The snapshot file.
        path: PathBuf,
        /// Why.
        #[source]
        source: serde_json::Error,
    },
    /// Steps meant to run while a command runs did not start before it ended.
    #[error("the steps of `while` waited for {condition}, which the command ended before")]
    ConcurrentNeverStarted {
        /// What they waited for.
        condition: String,
    },
    /// A run compares with a scenario that keeps no snapshot of what it compares.
    #[error("no scenario {scenario} keeps a snapshot of its {kind}")]
    NothingToCompare {
        /// The scenario compared with.
        scenario: ScenarioId,
        /// What is compared.
        kind: SnapshotKind,
    },
    /// A thread running steps beside a command ended abnormally.
    #[error("a thread running the steps of `while` ended abnormally")]
    ConcurrentPanicked,
    /// The command could not be waited for.
    #[error("the command could not be waited for")]
    Wait {
        /// Why.
        #[source]
        source: io::Error,
    },
    /// A signal could not be sent to the command.
    #[error("{signal} could not be sent to the command")]
    Signal {
        /// The signal.
        signal: SignalName,
        /// Why.
        #[source]
        source: SignalError,
    },
    /// A `docker compose` command of a step failed.
    #[error("`docker compose {action}` of `{project}` failed with {status}: {output}")]
    Compose {
        /// The compose project.
        project: ComposeProject,
        /// The subcommand, as a failure names it.
        action: String,
        /// Its exit status.
        status: ExitStatus,
        /// What it printed.
        output: String,
    },
    /// A restarted service did not answer again in time.
    #[error("`{service}` did not answer within {} of its restart", humantime::format_duration(*waited))]
    ServiceNeverBack {
        /// The service.
        service: Service,
        /// How long the harness waited.
        waited: Duration,
    },
    /// A tenant of Andromeda was asked for as the default tenant, which the suite never writes.
    #[error("an `ldTenant` step names a tenant, not the default tenant `-`")]
    LdDefaultTenant,
}
