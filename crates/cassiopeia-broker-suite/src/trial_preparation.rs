//! What a trial does before its scenario's steps: finding the binary, emptying its folder, checking
//! the services it needs, clearing what an earlier trial left; and before each run, writing the
//! scenario's files and manifests into its folder.

use crate::{
    command::CassiopeiaBinary,
    harness_error::{HarnessError, IoAction},
    load::tenant_reset::reset,
    manifest_spec::{ManifestSpec, TrialPath},
    placeholders::Placeholders,
    request_expectation::HttpMethod,
    scenario::ScenarioFolder,
    service::Service,
    stack::Stack,
    stack_client::{StackClient, StackRequest, Tenancy},
    suite_folders::SuiteFolders,
    tenant::Tenant,
    trial_failure::TrialCause,
    trial_folder::TrialFolder,
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{create_dir_all, read_dir, read_to_string, write},
    path::{Path, PathBuf},
};

/// The folder of a scenario's snapshots, which is never copied into a trial's folder.
const SNAPSHOTS: &str = "snapshots";

/// The scenario's own file, which is never copied into a trial's folder.
const SCENARIO_FILE: &str = "scenario.json5";

/// What a trial needs once it is prepared.
pub(crate) struct Prepared {
    /// The binary under test.
    pub(crate) binary: CassiopeiaBinary,
    /// The trial's folder, emptied.
    pub(crate) trial_folder: TrialFolder,
    /// The client every request of the trial goes through.
    pub(crate) client: StackClient,
}

/// Finds the binary, empties the trial's folder, checks that the services the scenario needs answer,
/// and clears what an earlier trial of the scenario left on the stack.
pub(crate) fn prepare(stack: &Stack, folder: &ScenarioFolder, trials: &Path, tenant: &Tenant) -> Result<Prepared, TrialCause> {
    let binary = CassiopeiaBinary::from_environment()?;
    let trial_folder = TrialFolder::prepare(trials, stack.name(), folder.scenario.id)?;
    let client = StackClient::new()?;
    let needed: BTreeSet<Service> = [Service::Orion, Service::Recorder, Service::Provider]
        .into_iter()
        .chain(folder.scenario.services.iter().copied())
        .collect();
    for service in &needed {
        let request = StackRequest::<Value> {
            service: *service,
            method: HttpMethod::Get,
            path: service.health_path(),
            tenancy: &Tenancy::default(),
            headers: &BTreeMap::new(),
            body: None,
        };
        client.send(&request)?.successful(&format!("checking that the {service} answers"))?;
    }
    reset(&client, stack, tenant, folder.scenario.serial, &needed)?;
    Ok(Prepared { binary, trial_folder, client })
}

/// Copies every file and folder of the scenario's folder but `scenario.json5` and its snapshots into
/// the trial's folder, and writes the manifests, every placeholder expanded.
pub(crate) fn write_trial_files<'m>(
    folder: &ScenarioFolder,
    manifests: impl Iterator<Item = (&'m TrialPath, &'m ManifestSpec)>,
    trial_folder: &TrialFolder,
    placeholders: &Placeholders,
    folders: &SuiteFolders,
) -> Result<(), HarnessError> {
    copy_expanded(&folder.folder, trial_folder.path(), placeholders, Depth::ScenarioFolder)?;
    for (name, manifest) in manifests {
        manifest.write(name, trial_folder.path(), placeholders, folders)?;
    }
    Ok(())
}

/// Where in the scenario's folder a copy is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Depth {
    /// The scenario's folder itself, whose `scenario.json5` and snapshots stay behind.
    ScenarioFolder,
    /// A folder inside it, copied whole.
    Inside,
}

/// Copies every file of `from` into `to`, its placeholders expanded, and every folder inside it.
fn copy_expanded(from: &Path, to: &Path, placeholders: &Placeholders, depth: Depth) -> Result<(), HarnessError> {
    let io = |action: IoAction, path: &Path| {
        let path: PathBuf = path.to_path_buf();
        move |source| HarnessError::Io { action, path, source }
    };
    create_dir_all(to).map_err(io(IoAction::Create, to))?;
    for entry in read_dir(from).map_err(io(IoAction::Read, from))? {
        let path = entry.map_err(io(IoAction::Read, from))?.path();
        let name = path.file_name().unwrap_or_default();
        let left_behind = depth == Depth::ScenarioFolder && (name == SCENARIO_FILE || name == SNAPSHOTS);
        let target = to.join(name);
        if left_behind {
            continue;
        }
        if path.is_dir() {
            copy_expanded(&path, &target, placeholders, Depth::Inside)?;
        } else {
            let text = read_to_string(&path).map_err(io(IoAction::Read, &path))?;
            write(&target, placeholders.expand(&text)).map_err(io(IoAction::Write, &target))?;
        }
    }
    Ok(())
}
