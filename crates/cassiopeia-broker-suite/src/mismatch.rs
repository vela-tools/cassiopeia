//! What a trial found other than its scenario expects.

use crate::{catalogue::SnapshotKind, request_expectation::CountExpectation, scenario_id::ScenarioId};
use std::path::PathBuf;
use thiserror::Error;

/// A stream a command prints on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
pub(crate) enum OutputStream {
    /// Standard output.
    #[strum(serialize = "standard output")]
    Stdout,
    /// Standard error.
    #[strum(serialize = "standard error")]
    Stderr,
}

/// What a trial found other than its scenario expects.
#[derive(Debug, Error)]
pub(crate) enum Mismatch {
    /// The command exited with another status.
    #[error("the command exited with {found}, not {expected}")]
    Exit {
        /// The status expected.
        expected: i32,
        /// What it ended with.
        found: String,
    },
    /// The run summary counted other reasons.
    #[error("the run summary counts the reasons [{found}], not [{expected}]")]
    Diagnostics {
        /// The reasons expected.
        expected: String,
        /// The reasons counted.
        found: String,
    },
    /// A text that must appear does not.
    #[error("the {stream} lacks `{text}`, once normalised")]
    TextMissing {
        /// The stream.
        stream: OutputStream,
        /// The text.
        text: String,
    },
    /// The output folder holds files where none were expected.
    #[error("the output folder holds {files}, though none was expected")]
    FilesNotEmpty {
        /// The files, joined.
        files: String,
    },
    /// The scenario compared with has no snapshot on the stack.
    #[error("the {kind} are compared with those of {scenario}, which has no snapshot `{}` on this stack yet", path.display())]
    SameAsUnrecorded {
        /// The scenario compared with.
        scenario: ScenarioId,
        /// What is compared.
        kind: SnapshotKind,
        /// The snapshot that is missing.
        path: PathBuf,
    },
    /// The value differs from another scenario's snapshot.
    #[error("the {kind} differ from the snapshot `{}` of {scenario}: {difference}", path.display())]
    SameAsDiffers {
        /// The scenario compared with.
        scenario: ScenarioId,
        /// What is compared.
        kind: SnapshotKind,
        /// Its snapshot.
        path: PathBuf,
        /// Where they first differ.
        difference: String,
    },
    /// The recorder journalled other requests.
    #[error("the recorder journalled\n{found}\nnot\n{expected}")]
    RequestsDiffer {
        /// The requests expected, one per line.
        expected: String,
        /// The requests journalled, one per line.
        found: String,
    },
    /// A request the run must not make was made.
    #[error("the recorder journalled `{url}`, which matches `{pattern}`")]
    RequestPresent {
        /// The pattern no request may match.
        pattern: String,
        /// The request that matched.
        url: String,
    },
    /// The provider received another number of requests.
    #[error("the provider received {found} requests of the trial, not {expected}")]
    ProviderCount {
        /// The count expected.
        expected: CountExpectation,
        /// The count received.
        found: u64,
    },
    /// A request of the scenario was answered with another status.
    #[error("`{url}` answered {found}, not {expected}: {body}")]
    AnswerStatus {
        /// The URL asked.
        url: String,
        /// The status expected.
        expected: u16,
        /// The status answered.
        found: u16,
        /// The body.
        body: String,
    },
    /// The answer to a request of the scenario lacks an entity.
    #[error("`{url}` answered without the entity `{id}`")]
    AnswerLacks {
        /// The URL asked.
        url: String,
        /// The entity's id.
        id: String,
    },
    /// A scenario marked as a known failure passed.
    #[error("the scenario passes, though it is marked as the known failure `{finding}`: remove `known`")]
    KnownPasses {
        /// The finding it is marked with.
        finding: String,
    },
}
