//! What a trial found other than its scenario expects.

use crate::{catalogue::SnapshotKind, request_expectation::CountExpectation, request_step::AnswerIds, scenario_id::ScenarioId};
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
    /// A text that must not appear does.
    #[error("the {stream} holds `{text}`, once normalised")]
    TextPresent {
        /// The stream.
        stream: OutputStream,
        /// The text.
        text: String,
    },
    /// The command ended sooner than expected.
    #[error("the command ran {found} ms, not at least {least} ms")]
    LastedTooShort {
        /// How long it ran, in milliseconds.
        found: u128,
        /// How long it must run at least, in milliseconds.
        least: u128,
    },
    /// No journalled request failed, so the read never met the restart its run checks the retry
    /// rule against, and showed nothing of the rule.
    #[error("no request the recorder journalled failed during the {restarts} restarts of the broker, so the read never met one")]
    RestartMissed {
        /// How many restarts of the broker the run's steps made.
        restarts: usize,
    },
    /// A request was not asked as the retry rule says.
    #[error("`{url}` was not asked as the retry rule says: {reason}")]
    RetryRuleBroken {
        /// The request's path and query, as journalled.
        url: String,
        /// How it differs from the rule.
        reason: String,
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
    /// The answer to a request of the scenario holds other entities.
    #[error("`{url}` answered with the entities [{found}], not {expected}")]
    AnswerIds {
        /// The URL asked.
        url: String,
        /// The ids expected.
        expected: AnswerIds,
        /// The ids answered, joined.
        found: String,
    },
    /// The recorder journalled fewer requests than a check of the run needs.
    #[error("the recorder journalled {found} requests of the run, not at least {least}")]
    RequestsTooFew {
        /// How many the check needs.
        least: usize,
        /// How many were journalled.
        found: usize,
    },
    /// Two journalled requests are closer together than the run expects.
    #[error("`{later}` was journalled {apart} ms after `{earlier}`, not at least {least} ms")]
    RequestsTooClose {
        /// The earlier request.
        earlier: String,
        /// The later request.
        later: String,
        /// How far apart they were, in milliseconds.
        apart: u64,
        /// How far apart they must be, in milliseconds.
        least: u128,
    },
    /// The run wrote one entity twice.
    #[error("the entity `{id}` was written twice")]
    IdWrittenTwice {
        /// The entity's id.
        id: String,
    },
    /// The run wrote other entities than the broker holds.
    #[error("the run wrote {written} entities and the broker holds {held}: missing {missing}; more {more}")]
    IdsDiffer {
        /// How many the run wrote.
        written: usize,
        /// How many the broker holds.
        held: usize,
        /// The first the run did not write.
        missing: String,
        /// The first the run wrote that the broker does not hold.
        more: String,
    },
    /// The run did not write every entity the broker held both before and after it.
    #[error("the broker held {lasting} entities throughout the run, and the run wrote {written}: missing {missing}")]
    LastingIdsMissing {
        /// How many entities the broker held throughout.
        lasting: usize,
        /// How many the run wrote.
        written: usize,
        /// The first it did not write.
        missing: String,
    },
    /// No journalled request matches a pattern one must match.
    #[error("no request the recorder journalled matches `{pattern}`; it journalled\n{found}")]
    RequestAbsent {
        /// The pattern.
        pattern: String,
        /// The requests journalled, one per line.
        found: String,
    },
    /// A command run as a step exited with another status.
    #[error("the step `{command}` exited with {found}, not {expected}")]
    StepExit {
        /// The command, its placeholders expanded.
        command: String,
        /// The status expected.
        expected: i32,
        /// What it ended with.
        found: String,
    },
    /// Andromeda holds entities of the trial where none were expected.
    #[error("Andromeda holds the entities {ids} of the trial's tenant, though none was expected")]
    LdNotEmpty {
        /// The ids, joined.
        ids: String,
    },
    /// Andromeda holds other entities than the run wrote into its files.
    #[error("Andromeda's entities differ from those the run wrote into its files: {difference}")]
    LdDiffersFromFiles {
        /// Where they first differ.
        difference: String,
    },
    /// A scenario marked as a known failure passed.
    #[error("the scenario passes, though it is marked as the known failure `{finding}`: remove `known`")]
    KnownPasses {
        /// The finding it is marked with.
        finding: String,
    },
}
