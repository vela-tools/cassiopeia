//! What a run expects: its exit status, the diagnostics its summary counts, what it prints, writes
//! and sends.

use crate::{
    broker_ids::IdsExpectation,
    broker_traits::{BrokerTraits, TraitRequirements},
    diagnostics::ReasonCode,
    ld_broker::LdExpectation,
    mismatch::{Mismatch, OutputStream},
    request_expectation::{CountExpectation, RequestsExpectation},
    scenario_id::ScenarioId,
    snapshot_check::SnapshotName,
    span::Span,
    written_folder::FolderSnapshot,
};
use serde::Deserialize;
use std::collections::BTreeSet;

/// What a run expects. Every member is optional but the exit status, which is 0 unless named, and
/// the diagnostics, which are none unless named: a run whose summary counts a reason its expectation
/// does not name fails.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Expectation {
    /// The exit status.
    #[serde(default)]
    pub(crate) exit: ExitExpectation,
    /// How long the command ran at least.
    #[serde(default)]
    pub(crate) lasted: Option<Lasted>,
    /// The reason codes the run summary's `Reasons` block counts, exactly.
    #[serde(default)]
    pub(crate) diagnostics: ExpectedDiagnostics,
    /// What the command prints on its standard output.
    #[serde(default)]
    pub(crate) stdout: Option<TextExpectation>,
    /// What the command prints on its standard error.
    #[serde(default)]
    pub(crate) stderr: Option<TextExpectation>,
    /// What the output folder holds.
    #[serde(default)]
    pub(crate) files: Option<FilesExpectation>,
    /// Which entities the output folder holds, compared with what the broker holds.
    #[serde(default)]
    pub(crate) ids: Option<IdsExpectation>,
    /// What a folder of the trial other than the output holds, such as the mappings a scaffold wrote.
    #[serde(default)]
    pub(crate) folder: Option<FolderSnapshot>,
    /// What Andromeda holds in the trial's tenant.
    #[serde(default)]
    pub(crate) ld: Option<LdExpectation>,
    /// The requests the recorder journalled for the trial.
    #[serde(default)]
    pub(crate) requests: Option<RequestsExpectation>,
    /// How many requests the provider received for the trial.
    #[serde(default)]
    pub(crate) provider: Option<CountExpectation>,
}

// What the catalogue check, which runs with the tests alone, asks of an expectation.
#[cfg(test)]
impl Expectation {
    /// Whether the expectation asserts something beyond the exit status, as every command's must.
    pub(crate) fn asserts_beyond_exit(&self) -> bool {
        !self.diagnostics.names_none()
            || self.lasted.is_some()
            || self.stdout.is_some()
            || self.stderr.is_some()
            || self.files.is_some()
            || self.ids.is_some()
            || self.folder.is_some()
            || self.ld.is_some()
            || self.requests.is_some()
            || self.provider.is_some()
    }

    /// Whether the expectation reads only what a stack holds, as a run of a request's must: no exit
    /// status, diagnostics, output or files, which only a command has.
    pub(crate) fn reads_only_the_stack(&self) -> bool {
        self.exit == ExitExpectation::default()
            && self.diagnostics.names_none()
            && self.lasted.is_none()
            && self.stdout.is_none()
            && self.stderr.is_none()
            && self.files.is_none()
            && self.ids.is_none()
            && self.folder.is_none()
    }

    /// The names of the snapshots the expectation compares with.
    pub(crate) fn snapshot_names(&self) -> Vec<&SnapshotName> {
        let texts = [&self.stdout, &self.stderr].into_iter().flatten().filter_map(|text| match text {
            TextExpectation::Snapshot(name) => Some(name),
            TextExpectation::Contains(_) | TextExpectation::Excludes(_) => None,
        });
        let files = self.files.iter().filter_map(|files| match files {
            FilesExpectation::Snapshot(name) => Some(name),
            FilesExpectation::Empty | FilesExpectation::SameAs(_) => None,
        });
        let folder = self.folder.iter().map(|folder| &folder.snapshot);
        let ld = self.ld.iter().filter_map(|ld| match ld {
            LdExpectation::Snapshot(name) | LdExpectation::History(name) => Some(name),
            LdExpectation::Empty | LdExpectation::SameAsFiles => None,
        });
        let requests = self.requests.iter().filter_map(|requests| match requests {
            RequestsExpectation::Snapshot(name) => Some(name),
            RequestsExpectation::SameAs(_)
            | RequestsExpectation::Exactly(_)
            | RequestsExpectation::EndsWith(_)
            | RequestsExpectation::Excludes(_)
            | RequestsExpectation::Includes(_)
            | RequestsExpectation::Apart(_)
            | RequestsExpectation::SecondAfter(_) => None,
        });
        texts.chain(files).chain(folder).chain(ld).chain(requests).collect()
    }
}

/// The exit status a command must end with: a status, or the one the guide's retry rule gives for
/// what the recorder journalled while a step restarted a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub(crate) enum ExitExpectation {
    /// This status.
    Status(i32),
    /// The status the rule gives.
    Rule(ExitRule),
}

impl Default for ExitExpectation {
    // A command is expected to succeed unless its run names another status; `Status` carries a value,
    // which `#[default]` cannot give.
    fn default() -> ExitExpectation {
        ExitExpectation::Status(0)
    }
}

/// A rule that decides a command's exit status from what the stack recorded while it ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ExitRule {
    /// The guide's retry rule: every request answered `429` or `5xx`, or not at all, is asked again
    /// 1s and then 2s later, three attempts in all, so a read whose request failed three times fails,
    /// naming its URL, and any other succeeds; every failure must fall within a restart a step made.
    /// Written `by-retry-rule`.
    ByRetryRule,
}

/// How long a command ran at least, from its start to its end, as a read that waits for a slow
/// answer or between its attempts shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Lasted {
    /// The least time.
    pub(crate) at_least: Span,
}

/// The reason codes a run summary counts, the same on every stack or by the stack's traits.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub(crate) enum ExpectedDiagnostics {
    /// These codes on every stack.
    Always(BTreeSet<ReasonCode>),
    /// On a stack, the codes of every entry whose traits it meets.
    ByTraits(Vec<TraitDiagnostics>),
}

impl Default for ExpectedDiagnostics {
    // No reason is expected unless one is named; an empty list is the `Always` form.
    fn default() -> ExpectedDiagnostics {
        ExpectedDiagnostics::Always(BTreeSet::new())
    }
}

// What the catalogue check, which runs with the tests alone, asks of the diagnostics expected.
#[cfg(test)]
impl ExpectedDiagnostics {
    /// Whether no stack is expected to count any reason.
    pub(crate) fn names_none(&self) -> bool {
        match self {
            ExpectedDiagnostics::Always(codes) => codes.is_empty(),
            ExpectedDiagnostics::ByTraits(entries) => entries.iter().all(|entry| entry.codes.is_empty()),
        }
    }
}

impl ExpectedDiagnostics {
    /// The codes expected on a stack of `traits`.
    pub(crate) fn on(&self, traits: &BrokerTraits) -> BTreeSet<&ReasonCode> {
        match self {
            ExpectedDiagnostics::Always(codes) => codes.iter().collect(),
            ExpectedDiagnostics::ByTraits(entries) => entries
                .iter()
                .filter(|entry| entry.traits.met_by(traits))
                .flat_map(|entry| entry.codes.iter())
                .collect(),
        }
    }
}

/// The reason codes expected on the stacks that meet some traits.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct TraitDiagnostics {
    /// The traits a stack meets.
    pub(crate) traits: TraitRequirements,
    /// The codes counted there.
    pub(crate) codes: BTreeSet<ReasonCode>,
}

/// What a command prints on one of its streams, after normalisation.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum TextExpectation {
    /// The whole text equals the scenario's snapshot of this name.
    Snapshot(SnapshotName),
    /// Each of these texts appears in it.
    Contains(Vec<String>),
    /// None of these texts appears in it as printed, before normalisation, such as a secret the
    /// command must mask.
    Excludes(Vec<String>),
}

/// Checks that `printed`, what a command printed on `stream` once normalised, holds each of `texts`,
/// as a run or a command step checks the texts its output must hold.
pub(crate) fn require_texts(stream: OutputStream, texts: &[String], printed: &str) -> Result<(), Mismatch> {
    match texts.iter().find(|text| !printed.contains(text.as_str())) {
        Some(text) => Err(Mismatch::TextMissing {
            stream,
            // The failure outlives the expectation it quotes.
            text: text.clone(),
        }),
        None => Ok(()),
    }
}

/// Checks that `printed`, what a command printed on `stream`, holds none of `texts`.
pub(crate) fn refuse_texts(stream: OutputStream, texts: &[String], printed: &str) -> Result<(), Mismatch> {
    match texts.iter().find(|text| printed.contains(text.as_str())) {
        Some(text) => Err(Mismatch::TextPresent {
            stream,
            // The failure outlives the expectation it quotes.
            text: text.clone(),
        }),
        None => Ok(()),
    }
}

/// What the output folder holds once the command has ended.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum FilesExpectation {
    /// No file.
    Empty,
    /// Every file, its entities sorted by id, equals the scenario's snapshot of this name.
    Snapshot(SnapshotName),
    /// Every file equals what the `files` snapshot of another scenario holds on the same stack, so
    /// data loaded another way is shown to read the same.
    SameAs(ScenarioId),
}

#[cfg(test)]
mod tests {
    use crate::{
        broker_traits::BrokerTraits,
        expectation::{ExitExpectation, ExitRule, Expectation, FilesExpectation, TextExpectation, refuse_texts, require_texts},
        mismatch::OutputStream,
        stack::MongoDbVersion,
    };
    use pretty_assertions::assert_eq;
    use semver::Version;
    use std::{str::FromStr, time::Duration};

    #[test]
    fn the_diagnostics_by_traits_are_those_of_the_entries_a_stack_meets() {
        let expectation: Expectation =
            serde_json5::from_str(r#"{ diagnostics: [{ traits: { servicePath: false }, codes: ["collect-service-paths-unreported"] }] }"#).unwrap();
        let traits = |release: &str| BrokerTraits::of(&Version::parse(release).unwrap(), MongoDbVersion::from_str("4.4").unwrap());

        assert_eq!(expectation.diagnostics.on(&traits("3.10.1")).len(), 1);
        assert!(expectation.diagnostics.on(&traits("3.11.0")).is_empty());
    }

    #[test]
    fn an_expectation_reads_each_member_in_its_own_form() {
        let expectation: Expectation = serde_json5::from_str(r#"{ exit: 1, stderr: { contains: ["Orion 1.13.0"] }, files: "empty" }"#).unwrap();

        assert_eq!(expectation.exit, ExitExpectation::Status(1));
        assert_eq!(expectation.files, Some(FilesExpectation::Empty));
        assert_eq!(expectation.stderr, Some(TextExpectation::Contains(vec!["Orion 1.13.0".to_owned()])));
    }

    #[test]
    fn an_exit_status_is_a_number_or_the_retry_rule() {
        let expectation: Expectation = serde_json5::from_str(r#"{ exit: "by-retry-rule", lasted: { atLeast: "3s" } }"#).unwrap();

        assert_eq!(expectation.exit, ExitExpectation::Rule(ExitRule::ByRetryRule));
        assert_eq!(expectation.lasted.map(|lasted| lasted.at_least.duration()), Some(Duration::from_secs(3)));
        assert_eq!(Expectation::default().exit, ExitExpectation::Status(0));
        assert!(serde_json5::from_str::<Expectation>(r#"{ exit: "by-guess" }"#).is_err());
    }

    #[test]
    fn texts_the_output_must_hold_or_must_not_hold_are_checked_one_by_one() {
        let texts = ["s3cret".to_owned(), "token".to_owned()];

        assert!(require_texts(OutputStream::Stderr, &texts, "the token s3cret was sent").is_ok());
        assert!(require_texts(OutputStream::Stderr, &texts, "the token was sent").is_err());
        assert!(refuse_texts(OutputStream::Stderr, &texts, "nothing to see").is_ok());
        assert!(refuse_texts(OutputStream::Stderr, &texts, "the token was sent").is_err());
    }

    #[test]
    fn an_expectation_names_its_snapshots_and_what_it_compares_with() {
        let expectation: Expectation = serde_json5::from_str(
            r#"{
                exit: 1,
                diagnostics: ["ingest-source-unavailable"],
                stdout: { snapshot: "notes" },
                stderr: { contains: ["Orion 1.13.0"] },
                files: "empty",
                folder: { path: "m", snapshot: "mappings" },
                requests: { snapshot: "requests" },
            }"#,
        )
        .unwrap();

        assert_eq!(
            expectation.snapshot_names().iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["notes", "mappings", "requests"]
        );
        assert!(expectation.asserts_beyond_exit());
        assert!(!expectation.reads_only_the_stack());
    }

    #[test]
    fn an_expectation_of_the_exit_status_alone_asserts_nothing_more() {
        let expectation: Expectation = serde_json5::from_str("{ exit: 0 }").unwrap();

        assert!(!expectation.asserts_beyond_exit());
        assert!(expectation.reads_only_the_stack());
    }

    #[test]
    fn the_ids_alone_assert_what_a_command_wrote() {
        let expectation: Expectation = serde_json5::from_str(r#"{ ids: "every-entity" }"#).unwrap();

        assert!(expectation.asserts_beyond_exit());
        assert!(!expectation.reads_only_the_stack());
    }
}
