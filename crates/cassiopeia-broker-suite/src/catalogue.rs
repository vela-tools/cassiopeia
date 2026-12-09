//! Every scenario of the suite, read once, and the snapshots one scenario compares with another's.

use crate::{
    expectation::FilesExpectation,
    format_error::FormatError,
    harness_error::HarnessError,
    request_expectation::RequestsExpectation,
    scenario::ScenarioFolder,
    scenario_id::ScenarioId,
    snapshot_check::{SnapshotName, SnapshotPlace},
    stack::Stack,
    suite_folders::SuiteFolders,
};

/// What a snapshot another scenario compares with records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "lowercase")]
pub(crate) enum SnapshotKind {
    /// The files a run wrote.
    Files,
    /// The requests the recorder journalled.
    Requests,
}

/// A snapshot of a scenario on a stack: where its scenario keeps it, and its name.
#[derive(Debug, Clone)]
pub(crate) struct LocatedSnapshot {
    /// Where the scenario keeps its snapshots on the stack.
    pub(crate) place: SnapshotPlace,
    /// The snapshot's name.
    pub(crate) name: SnapshotName,
}

/// Every scenario of the suite.
#[derive(Debug, Clone)]
pub(crate) struct Catalogue {
    folders: SuiteFolders,
    scenarios: Vec<ScenarioFolder>,
}

impl Catalogue {
    /// Reads every scenario of `folders`.
    pub(crate) fn read(folders: SuiteFolders) -> Result<Catalogue, FormatError> {
        let scenarios = ScenarioFolder::every(&folders)?;
        Ok(Catalogue { folders, scenarios })
    }

    /// The suite's folders.
    pub(crate) const fn folders(&self) -> &SuiteFolders {
        &self.folders
    }

    /// Every scenario, family by family.
    pub(crate) fn scenarios(&self) -> &[ScenarioFolder] {
        &self.scenarios
    }

    /// The scenario `id`.
    pub(crate) fn scenario(&self, id: ScenarioId) -> Option<&ScenarioFolder> {
        self.scenarios.iter().find(|folder| folder.scenario.id == id)
    }

    /// The first snapshot of `kind` the scenario `id` compares a run with, where it is kept on
    /// `stack`.
    pub(crate) fn snapshot_of(&self, id: ScenarioId, kind: SnapshotKind, stack: &Stack) -> Result<LocatedSnapshot, HarnessError> {
        let unknown = || HarnessError::NothingToCompare { scenario: id, kind };
        let folder = self.scenario(id).ok_or_else(unknown)?;
        let name = snapshot_named(folder, kind).ok_or_else(unknown)?;
        Ok(LocatedSnapshot {
            place: SnapshotPlace::new(&folder.folder, stack.traits().snapshot_suffix(&folder.scenario.snapshot_by)),
            // The located snapshot outlives the scenario it is read from.
            name: name.clone(),
        })
    }
}

/// The name of the first snapshot of `kind` the scenario of `folder` compares a run with.
pub(crate) fn snapshot_named(folder: &ScenarioFolder, kind: SnapshotKind) -> Option<&SnapshotName> {
    folder.scenario.run.iter().find_map(|run| match kind {
        SnapshotKind::Files => match &run.expect.files {
            Some(FilesExpectation::Snapshot(name)) => Some(name),
            Some(FilesExpectation::Empty | FilesExpectation::SameAs(_)) | None => None,
        },
        SnapshotKind::Requests => match &run.expect.requests {
            Some(RequestsExpectation::Snapshot(name)) => Some(name),
            Some(
                RequestsExpectation::SameAs(_)
                | RequestsExpectation::Exactly(_)
                | RequestsExpectation::EndsWith(_)
                | RequestsExpectation::Excludes(_)
                | RequestsExpectation::Includes(_)
                | RequestsExpectation::Apart(_)
                | RequestsExpectation::SecondAfter(_),
            )
            | None => None,
        },
    })
}
