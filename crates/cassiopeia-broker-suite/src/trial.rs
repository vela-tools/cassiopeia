//! The trials of one stack: one per scenario that applies to it, each ignored unless asked for.

use crate::{
    catalogue::Catalogue,
    command::{CassiopeiaBinary, run_command},
    concurrent_steps::run_beside,
    expectation_check::{CheckContext, check},
    harness_error::{HarnessError, IoAction},
    load::{Loader, stack_request::send_checked, tenant_reset::reset},
    manifest_spec::{ManifestSpec, TrialPath},
    mismatch::Mismatch,
    normalisation::Normalisation,
    placeholders::Placeholders,
    request_expectation::HttpMethod,
    scenario::{Concurrency, ScenarioFolder},
    scenario_run::{RunAction, ScenarioRun, Via},
    service::Service,
    snapshot_check::SnapshotPlace,
    stack::{Stack, StackName},
    stack_client::{StackClient, StackRequest, Tenancy},
    suite_folders::SuiteFolders,
    tenant::Tenant,
    trial_failure::{TrialCause, TrialFailure, TrialStage},
    trial_folder::TrialFolder,
};
use libtest_mimic::{Failed, Trial};
use serde_json::Value;
use std::{
    any::Any,
    collections::{BTreeMap, BTreeSet},
    env::var,
    fs::{read_dir, read_to_string, write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
};

/// The environment variable that names the stack the trials run against.
const STACK_VARIABLE: &str = "BROKER_SUITE_STACK";

/// The trials of the stack `BROKER_SUITE_STACK` names, each keeping its folder under `trials_folder`.
///
/// Every trial is ignored, so a test run lists them without contacting anything, and `--ignored`
/// runs them. A trial is named after its family and its scenario's folder, such as
/// `A::A02-older-broker-without-registration`, after `serial::` when it runs alone. Without
/// `BROKER_SUITE_STACK` every scenario is listed, and each fails naming the variable once run; a
/// catalogue or a stack that cannot be read is one failing trial that says why.
#[must_use]
pub fn trials(trials_folder: &Path) -> Vec<Trial> {
    let catalogue = match Catalogue::read(SuiteFolders::of_crate()) {
        Ok(catalogue) => Arc::new(catalogue),
        Err(error) => return vec![failing("catalogue", error.to_string())],
    };
    let stack = match var(STACK_VARIABLE).ok().map(|name| StackName::from_str(&name)) {
        None => None,
        Some(Ok(name)) => match Stack::read(catalogue.folders(), name) {
            Ok(stack) => Some(Arc::new(stack)),
            Err(error) => return vec![failing("stack", unknown_stack(catalogue.folders(), &error.to_string()))],
        },
        Some(Err(error)) => return vec![failing("stack", error.to_string())],
    };
    catalogue
        .scenarios()
        .iter()
        .enumerate()
        .filter(|(_, folder)| stack.as_ref().is_none_or(|stack| folder.scenario.brokers.admits(stack)))
        .map(|(index, folder)| {
            let prefix = match folder.scenario.serial {
                Concurrency::Serial => "serial::",
                Concurrency::Parallel => "",
            };
            let name = format!("{prefix}{}::{}", folder.scenario.id.family(), folder.name);
            let catalogue = Arc::clone(&catalogue);
            // Each trial owns a handle on the one stack, as it owns one on the catalogue.
            let stack = stack.clone();
            let trials_folder = trials_folder.to_path_buf();
            Trial::test(name, move || run_trial(&catalogue, stack.as_deref(), index, &trials_folder)).with_ignored_flag(true)
        })
        .collect()
}

/// Why the stack named cannot be read, and the stacks there are.
fn unknown_stack(folders: &SuiteFolders, reason: &str) -> String {
    match Stack::every(folders) {
        Ok(stacks) => {
            let names: Vec<String> = stacks.iter().map(|stack| stack.name().to_string()).collect();
            format!("{reason}; `{STACK_VARIABLE}` names one of {}", names.join(", "))
        }
        Err(error) => format!("{reason}; the stacks cannot be listed either: {error}"),
    }
}

/// A trial that fails at once with `message`, for what keeps every other trial from being made.
fn failing(name: &str, message: String) -> Trial {
    Trial::test(name, move || Err(Failed::from(message)))
}

/// Runs the scenario at `index` on `stack`, and reports a known failure as such.
fn run_trial(catalogue: &Catalogue, stack: Option<&Stack>, index: usize, trials_folder: &Path) -> Result<(), Failed> {
    let Some(folder) = catalogue.scenarios().get(index) else {
        return Ok(());
    };
    let Some(stack) = stack else {
        return Err(Failed::from(
            HarnessError::Environment {
                variable: STACK_VARIABLE,
                purpose: "the stack the trials run against, such as `orion-4.7.0`",
            }
            .to_string(),
        ));
    };
    let outcome = catch_unwind(AssertUnwindSafe(|| run_scenario(catalogue, stack, folder, trials_folder)));
    let result = match outcome {
        Ok(Ok(())) => Ok(()),
        Ok(Err(failure)) => Err(failure.to_string()),
        Err(panic) => Err(format!(
            "{}: a snapshot comparison failed: {}\nthe trial's folder: {}",
            folder.scenario.id,
            panic_message(panic.as_ref()),
            trials_folder.join(stack.name().as_ref()).join(folder.scenario.id.to_string()).display()
        )),
    };
    match (&folder.scenario.known, result) {
        (None, result) => result.map_err(Failed::from),
        (Some(finding), Err(message)) => {
            println!("{}: known failure `{finding}`: {message}", folder.scenario.id);
            Ok(())
        }
        // The failure outlives the scenario it names.
        (Some(finding), Ok(())) => Err(Failed::from(Mismatch::KnownPasses { finding: finding.clone() }.to_string())),
    }
}

/// The message a panic carried, as `insta` words a failed comparison.
fn panic_message(panic: &(dyn Any + Send)) -> String {
    // The message is borrowed from the panic, which ends with this call.
    panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|message| (*message).to_owned()))
        .unwrap_or_else(|| "no message".to_owned())
}

/// Runs one scenario on one stack: prepares the trial, writes the data, and runs and checks each run.
fn run_scenario(catalogue: &Catalogue, stack: &Stack, folder: &ScenarioFolder, trials_folder: &Path) -> Result<(), Box<TrialFailure>> {
    let scenario = &folder.scenario;
    let tenant = Tenant::of_scenario(scenario.id);
    let at = |stage: TrialStage, folder_path: &Path| {
        let folder_path = folder_path.to_path_buf();
        move |cause: TrialCause| {
            Box::new(TrialFailure {
                scenario: scenario.id,
                // The stage and the folder are shared by every step of the stage, any of which can fail.
                stage: stage.clone(),
                cause,
                folder: folder_path.clone(),
            })
        }
    };
    let pending = trials_folder.join(stack.name().as_ref()).join(scenario.id.to_string());
    let prepared = prepare(stack, folder, trials_folder, &tenant).map_err(at(TrialStage::Preparation, &pending))?;
    let Prepared { binary, trial_folder, client } = prepared;
    let folders = catalogue.folders();
    let normalisation = Normalisation::for_trial(trial_folder.path(), &tenant);
    let place = SnapshotPlace::new(&folder.folder, stack.traits().snapshot_suffix(&scenario.snapshot_by));
    let placeholders = |via: Via| Placeholders::new(via.service(), &tenant, trial_folder.path(), &trial_folder.out(), folders);
    let load_placeholders = placeholders(Via::Orion);
    let loader = Loader {
        client: &client,
        stack,
        folders,
        scenario_folder: &folder.folder,
        tenant: &tenant,
        placeholders: &load_placeholders,
    };
    for (index, step) in scenario.load.iter().enumerate() {
        loader.apply(step).map_err(at(TrialStage::Load(index + 1), trial_folder.path()))?;
    }
    let context = CheckContext {
        catalogue,
        stack,
        client: &client,
        tenant: &tenant,
        folder: trial_folder.path(),
        out: &trial_folder.out(),
        normalisation: &normalisation,
        place: &place,
    };
    for (index, run) in scenario.run.iter().enumerate() {
        let number = index + 1;
        let via = match &run.action {
            RunAction::Command(command) => command.via,
            RunAction::Request(_) => Via::Orion,
        };
        let run_placeholders = placeholders(via);
        let loader = Loader {
            placeholders: &run_placeholders,
            ..loader
        };
        let fail = at(TrialStage::Run(number, describe(run)), trial_folder.path());
        for step in &run.before {
            loader.apply(step).map_err(&fail)?;
        }
        let manifests = scenario.manifests.iter().chain(&run.manifests);
        write_trial_files(folder, manifests, &trial_folder, &run_placeholders, folders).map_err(|error| fail(error.into()))?;
        let outcome = match &run.action {
            RunAction::Command(command) => {
                let arguments: Vec<String> = command.arguments.iter().map(|argument| run_placeholders.expand(argument)).collect();
                let outcome = run_command(&binary, &arguments, &trial_folder, number, |running| {
                    run_beside(&command.concurrent, &loader, running)
                });
                Some(outcome.map_err(&fail)?)
            }
            RunAction::Request(request) => {
                send_checked(&loader, request).map_err(&fail)?;
                None
            }
        };
        check(&run.expect, outcome.as_ref(), &context).map_err(fail)?;
    }
    Ok(())
}

/// What a trial needs once it is prepared.
struct Prepared {
    binary: CassiopeiaBinary,
    trial_folder: TrialFolder,
    client: StackClient,
}

/// Finds the binary, empties the trial's folder, checks that the services the scenario needs answer,
/// and clears what an earlier trial of the scenario left on the stack.
fn prepare(stack: &Stack, folder: &ScenarioFolder, trials: &Path, tenant: &Tenant) -> Result<Prepared, TrialCause> {
    let binary = CassiopeiaBinary::from_environment()?;
    let trial_folder = TrialFolder::prepare(trials, stack.name(), folder.scenario.id)?;
    let client = StackClient::new()?;
    let needed: BTreeSet<Service> = [Service::Orion, Service::Recorder, Service::Provider]
        .into_iter()
        .chain(folder.scenario.services.iter().copied())
        .collect();
    for service in needed {
        let request = StackRequest::<Value> {
            service,
            method: HttpMethod::Get,
            path: service.health_path(),
            tenancy: &Tenancy::default(),
            headers: &BTreeMap::new(),
            body: None,
        };
        client.send(&request)?.successful(&format!("checking that the {service} answers"))?;
    }
    reset(&client, stack, tenant, folder.scenario.serial)?;
    Ok(Prepared { binary, trial_folder, client })
}

/// A run as written, for a failure's message.
fn describe(run: &ScenarioRun) -> String {
    match &run.action {
        RunAction::Command(command) => command.arguments.join(" "),
        RunAction::Request(request) => format!("{} {}", request.method, request.path),
    }
}

/// Copies every file of the scenario's folder but `scenario.json5` and its snapshots into the trial's
/// folder, and writes the manifests, every placeholder expanded.
fn write_trial_files<'m>(
    folder: &ScenarioFolder,
    manifests: impl Iterator<Item = (&'m TrialPath, &'m ManifestSpec)>,
    trial_folder: &TrialFolder,
    placeholders: &Placeholders,
    folders: &SuiteFolders,
) -> Result<(), HarnessError> {
    let io = |action: IoAction, path: &Path| {
        let path: PathBuf = path.to_path_buf();
        move |source| HarnessError::Io { action, path, source }
    };
    for entry in read_dir(&folder.folder).map_err(io(IoAction::Read, &folder.folder))? {
        let path = entry.map_err(io(IoAction::Read, &folder.folder))?.path();
        let own = path.file_name().is_some_and(|name| name != "scenario.json5");
        if own && path.is_file() {
            let text = read_to_string(&path).map_err(io(IoAction::Read, &path))?;
            let target = trial_folder.path().join(path.file_name().unwrap_or_default());
            write(&target, placeholders.expand(&text)).map_err(io(IoAction::Write, &target))?;
        }
    }
    for (name, manifest) in manifests {
        manifest.write(name, trial_folder.path(), placeholders, folders)?;
    }
    Ok(())
}
