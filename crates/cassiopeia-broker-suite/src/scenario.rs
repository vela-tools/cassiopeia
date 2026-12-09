//! A scenario, as its `scenario.json5` holds it, and the folder it is read from.

use crate::{
    broker_selection::BrokerSelection,
    broker_traits::TraitName,
    format_error::{Document, FormatError},
    manifest_spec::{ManifestSpec, TrialPath},
    scenario_id::{Family, ScenarioId},
    scenario_run::ScenarioRun,
    service::Service,
    step::Step,
    suite_folders::SuiteFolders,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{read_dir, read_to_string},
    path::{Path, PathBuf},
    str::FromStr,
};

/// Whether a scenario's trial may run beside others.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "bool")]
pub(crate) enum Concurrency {
    /// Beside the other trials of the stack.
    #[default]
    Parallel,
    /// Alone: it reads the default tenant, uses `orion-single`, creates an index, waits for the TTL
    /// monitor, loads a broker hard, restarts a service or stops a process. Written `serial: true`.
    Serial,
}

impl From<bool> for Concurrency {
    fn from(serial: bool) -> Concurrency {
        if serial { Concurrency::Serial } else { Concurrency::Parallel }
    }
}

/// A scenario.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Scenario {
    /// Its id, which its folder's name starts with.
    pub(crate) id: ScenarioId,
    /// What it shows, in a sentence.
    pub(crate) title: String,
    /// The stacks it runs on.
    pub(crate) brokers: BrokerSelection,
    /// Whether it runs alone.
    #[serde(default)]
    pub(crate) serial: Concurrency,
    /// The services beside Orion it needs, checked before it starts.
    #[serde(default)]
    pub(crate) services: BTreeSet<Service>,
    /// The traits whose values keep its snapshots apart, one snapshot per combination.
    #[serde(default)]
    pub(crate) snapshot_by: Vec<TraitName>,
    /// Manifests written into the trial's folder before every run.
    #[serde(default)]
    pub(crate) manifests: BTreeMap<TrialPath, ManifestSpec>,
    /// The steps that put data in the broker, in order.
    #[serde(default)]
    pub(crate) load: Vec<Step>,
    /// The runs, in order.
    pub(crate) run: Vec<ScenarioRun>,
    /// A finding that makes the scenario fail until it is fixed: the trial reports the failure as
    /// known, and fails once the scenario passes.
    #[serde(default)]
    pub(crate) known: Option<String>,
}

/// A scenario and the folder it is read from.
#[derive(Debug, Clone)]
pub(crate) struct ScenarioFolder {
    /// The folder, `scenarios/<family>/<id>-<slug>`.
    pub(crate) folder: PathBuf,
    /// The folder's name.
    pub(crate) name: String,
    /// The scenario.
    pub(crate) scenario: Scenario,
}

impl ScenarioFolder {
    /// Reads the scenario of `folder`, whose name must start with an id and `-`.
    pub(crate) fn read(folder: &Path) -> Result<ScenarioFolder, FormatError> {
        let name = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let id = name.split_once('-').map_or(name.as_str(), |(id, _)| id);
        ScenarioId::from_str(id).map_err(|source| FormatError::FolderName {
            path: folder.to_path_buf(),
            source,
        })?;
        let path = folder.join("scenario.json5");
        // The failure owns the path, which the parse below still reads from.
        let text = read_to_string(&path).map_err(|source| FormatError::Unreadable { path: path.clone(), source })?;
        let scenario = serde_json5::from_str(&text).map_err(|source| FormatError::Unparsable {
            path,
            document: Document::Scenario,
            source,
        })?;
        Ok(ScenarioFolder {
            folder: folder.to_path_buf(),
            name,
            scenario,
        })
    }

    /// Every scenario, family by family, in the order of their folders' names.
    pub(crate) fn every(folders: &SuiteFolders) -> Result<Vec<ScenarioFolder>, FormatError> {
        let mut scenarios = Vec::new();
        for family in sorted_folders(&folders.scenarios())? {
            let is_family = family
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| Family::from_str(name).is_ok());
            if is_family {
                for folder in sorted_folders(&family)? {
                    scenarios.push(ScenarioFolder::read(&folder)?);
                }
            }
        }
        Ok(scenarios)
    }
}

/// The folders inside `folder`, sorted by name.
fn sorted_folders(folder: &Path) -> Result<Vec<PathBuf>, FormatError> {
    let unreadable = |source| FormatError::Unreadable {
        path: folder.to_path_buf(),
        source,
    };
    let mut folders = Vec::new();
    for entry in read_dir(folder).map_err(unreadable)? {
        let path = entry.map_err(unreadable)?.path();
        if path.is_dir() {
            folders.push(path);
        }
    }
    folders.sort();
    Ok(folders)
}
