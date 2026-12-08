//! What a run expects: its exit status, the diagnostics its summary counts, what it prints, writes
//! and sends.

use crate::{
    broker_traits::{BrokerTraits, TraitRequirements},
    diagnostics::ReasonCode,
    request_expectation::{CountExpectation, RequestsExpectation},
    scenario_id::ScenarioId,
    snapshot_check::SnapshotName,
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
    pub(crate) exit: i32,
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
    /// The requests the recorder journalled for the trial.
    #[serde(default)]
    pub(crate) requests: Option<RequestsExpectation>,
    /// How many requests the provider received for the trial.
    #[serde(default)]
    pub(crate) provider: Option<CountExpectation>,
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
        expectation::{Expectation, FilesExpectation, TextExpectation},
        stack::MongoDbVersion,
    };
    use pretty_assertions::assert_eq;
    use semver::Version;
    use std::str::FromStr;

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

        assert_eq!(expectation.exit, 1);
        assert_eq!(expectation.files, Some(FilesExpectation::Empty));
        assert_eq!(expectation.stderr, Some(TextExpectation::Contains(vec!["Orion 1.13.0".to_owned()])));
    }
}
