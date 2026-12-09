//! The trials of one stack: one per scenario that applies to it, each ignored unless asked for.

use crate::{
    broker_ids::{IdsCheck, IdsExpectation, held_ids},
    catalogue::Catalogue,
    command::{LogName, VariableName, run_command},
    concurrent_steps::run_beside,
    expectation_check::{CheckContext, RunRecord, check},
    harness_error::HarnessError,
    load::{Loader, command_step::CommandSteps, service_restart::Outages, stack_request::send_checked, tenant_reset::clear_journal},
    mismatch::Mismatch,
    normalisation::Normalisation,
    placeholders::Placeholders,
    scenario::{Concurrency, ScenarioFolder},
    scenario_run::{RunAction, ScenarioRun, Via},
    snapshot_check::SnapshotPlace,
    stack::{Stack, StackName},
    stack_trials::{StackTrials, TrialThreads},
    suite_folders::SuiteFolders,
    tenant::Tenant,
    trial_failure::{TrialCause, TrialFailure, TrialStage},
    trial_preparation::{Prepared, prepare, write_trial_files},
};
use libtest_mimic::{Failed, Trial};
use std::{
    any::Any,
    collections::BTreeMap,
    env::var,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    str::FromStr,
    sync::{Arc, atomic::AtomicUsize},
    time::SystemTime,
};

/// The environment variable that names the stack the trials run against.
const STACK_VARIABLE: &str = "BROKER_SUITE_STACK";

/// The trials of the stack `BROKER_SUITE_STACK` names, each keeping its folder under `trials_folder`,
/// and how many of them run at once.
///
/// Every trial is ignored, so a test run lists them without contacting anything, and `--ignored`
/// runs them. A trial is named after its family and its scenario's folder, such as
/// `A::A02-older-broker-without-registration`, after `serial::` when it runs alone. The trials of a
/// stack whose broker can serve one request's dates to another run one at a time. Without
/// `BROKER_SUITE_STACK` every scenario is listed, and each fails naming the variable once run; a
/// catalogue or a stack that cannot be read is one failing trial that says why.
#[must_use]
pub fn trials(trials_folder: &Path) -> StackTrials {
    let catalogue = match Catalogue::read(SuiteFolders::of_crate()) {
        Ok(catalogue) => Arc::new(catalogue),
        Err(error) => return failing("catalogue", error.to_string()),
    };
    let stack = match var(STACK_VARIABLE).ok().map(|name| StackName::from_str(&name)) {
        None => None,
        Some(Ok(name)) => match Stack::read(catalogue.folders(), name) {
            Ok(stack) => Some(Arc::new(stack)),
            Err(error) => return failing("stack", unknown_stack(catalogue.folders(), &error.to_string())),
        },
        Some(Err(error)) => return failing("stack", error.to_string()),
    };
    let threads = stack.as_deref().map_or(TrialThreads::AsAsked, |stack| TrialThreads::of(stack.traits()));
    let trials = catalogue
        .scenarios()
        .iter()
        .enumerate()
        .filter(|(_, folder)| stack.as_ref().is_none_or(|stack| stack.runs(&folder.scenario)))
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
        .collect();
    StackTrials::new(trials, threads)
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

/// The one trial, failing at once with `message`, of what keeps every other trial from being made.
fn failing(name: &str, message: String) -> StackTrials {
    StackTrials::new(vec![Trial::test(name, move || Err(Failed::from(message)))], TrialThreads::AsAsked)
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
    let started = SystemTime::now();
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
    let normalisation = Normalisation::for_trial(trial_folder.path(), folders, &tenant, started, client.ports());
    let outages = Outages::default();
    let place = SnapshotPlace::new(&folder.folder, stack.traits().snapshot_suffix(&scenario.snapshot_by));
    let ports = client.ports();
    let placeholders = |via: Via, run: usize| Placeholders::new(via.service(), ports, &tenant, trial_folder.path(), &trial_folder.out(run), folders);
    let load_placeholders = placeholders(Via::Orion, 1);
    let commands = CommandSteps {
        binary: &binary,
        normalisation: &normalisation,
        count: AtomicUsize::new(0),
    };
    let loader = Loader {
        client: &client,
        stack,
        folders,
        scenario_folder: &folder.folder,
        tenant: &tenant,
        placeholders: &load_placeholders,
        trial_folder: &trial_folder,
        commands: &commands,
        outages: &outages,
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
        normalisation: &normalisation,
        place: &place,
        outages: &outages,
    };
    for (index, run) in scenario.run.iter().enumerate() {
        let number = index + 1;
        let via = match &run.action {
            RunAction::Command(command) => command.via,
            RunAction::Request(_) => Via::Orion,
        };
        let run_placeholders = placeholders(via, number);
        let loader = Loader {
            placeholders: &run_placeholders,
            ..loader
        };
        let fail = at(TrialStage::Run(number, describe(run)), trial_folder.path());
        for step in &run.before {
            loader.apply(step).map_err(&fail)?;
        }
        clear_journal(&client, &tenant, scenario.serial).map_err(|error| fail(error.into()))?;
        let manifests = scenario.manifests.iter().chain(&run.manifests);
        write_trial_files(folder, manifests, &trial_folder, &run_placeholders, folders).map_err(|error| fail(error.into()))?;
        let held_before;
        let ids = match run.expect.ids {
            Some(IdsExpectation::EveryEntity) => Some(IdsCheck::EveryEntity),
            Some(IdsExpectation::EveryLastingEntity) => {
                held_before = held_ids(&client, &tenant).map_err(|error| fail(error.into()))?;
                Some(IdsCheck::EveryLastingEntity { before: &held_before })
            }
            None => None,
        };
        let outcome = match &run.action {
            RunAction::Command(command) => {
                let arguments: Vec<String> = command.arguments.iter().map(|argument| run_placeholders.expand(argument)).collect();
                let variables = expanded_variables(&command.variables, &run_placeholders);
                let outcome = run_command(&binary, &arguments, &variables, &trial_folder, LogName::Run(number), |pid, running| {
                    run_beside(&command.concurrent, command.signal.as_ref(), &loader, pid, running)
                });
                Some(outcome.map_err(&fail)?)
            }
            RunAction::Request(request) => {
                send_checked(&loader, request).map_err(&fail)?;
                None
            }
        };
        let out = trial_folder.out(number);
        let record = RunRecord { number, out: &out, ids };
        check(&run.expect, outcome.as_ref(), &record, &context).map_err(fail)?;
    }
    Ok(())
}

/// A run as written, for a failure's message.
fn describe(run: &ScenarioRun) -> String {
    match &run.action {
        RunAction::Command(command) => command.arguments.join(" "),
        RunAction::Request(request) => format!("{} {}", request.method, request.path),
    }
}

/// `variables` with every placeholder in their values expanded, as a command's environment holds them.
fn expanded_variables(variables: &BTreeMap<VariableName, String>, placeholders: &Placeholders) -> BTreeMap<VariableName, String> {
    variables
        .iter()
        // The command's environment owns each name, beside its value expanded anew.
        .map(|(name, value)| (name.clone(), placeholders.expand(value)))
        .collect()
}
