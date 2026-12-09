//! The check of every scenario, dataset, stack and snapshot of the suite, which runs with the
//! workspace's own tests, so a broken scenario fails a pull request rather than the weekly run.

use crate::{
    broker_selection::BrokerSelection,
    catalogue::{Catalogue, SnapshotKind, snapshot_named},
    catalogue_problem::CatalogueProblem,
    dataset::{Dataset, DatasetName},
    expectation::{ExitExpectation, ExitRule, FilesExpectation},
    format_error::{Document, FormatError},
    mongo_step::MongoScript,
    request_expectation::RequestsExpectation,
    scenario::{Concurrency, Scenario, ScenarioFolder},
    scenario_id::{Family, ScenarioId},
    scenario_run::{CommandAction, RunAction, ScenarioRun, Via},
    service::Service,
    snapshot_check::SnapshotPlace,
    stack::Stack,
    step::Step,
};
use std::{
    collections::BTreeSet,
    fs::{read_dir, read_to_string},
    path::Path,
};
use strum::IntoEnumIterator;

/// The catalogue and every stack it is checked against.
struct CheckedCatalogue<'c> {
    catalogue: &'c Catalogue,
    stacks: Vec<Stack>,
}

impl CheckedCatalogue<'_> {
    /// Every problem of the catalogue, none when it is whole.
    fn problems(&self) -> Vec<CatalogueProblem> {
        let mut problems = self.family_problems();
        for folder in self.catalogue.scenarios() {
            problems.extend(self.scenario_problems(folder));
        }
        problems.extend(self.unreferenced_snapshots());
        problems.extend(self.stack_problems());
        problems
    }

    /// Scenarios held twice, and scenarios of the list no folder holds.
    fn family_problems(&self) -> Vec<CatalogueProblem> {
        let found: BTreeSet<ScenarioId> = self.catalogue.scenarios().iter().map(|folder| folder.scenario.id).collect();
        let found = &found;
        let duplicates = self
            .catalogue
            .scenarios()
            .iter()
            .enumerate()
            .filter(|(index, folder)| {
                self.catalogue.scenarios()[..*index]
                    .iter()
                    .any(|earlier| earlier.scenario.id == folder.scenario.id)
            })
            .map(|(_, folder)| CatalogueProblem::Duplicate { id: folder.scenario.id });
        let missing = Family::iter()
            .flat_map(|family| (1..=family.size()).filter_map(move |number| ScenarioId::of(family, number).ok()))
            .filter(|id| !found.contains(id))
            .map(|id| CatalogueProblem::Missing { id });
        duplicates.chain(missing).collect()
    }

    /// The problems of one scenario: its id, the files it names, what its runs compare with.
    fn scenario_problems(&self, folder: &ScenarioFolder) -> Vec<CatalogueProblem> {
        let scenario = &folder.scenario;
        let id = scenario.id;
        let mut problems = Vec::new();
        if named_id(folder) != id.to_string()
            || folder
                .folder
                .parent()
                .and_then(|family| family.file_name())
                .is_none_or(|family| family != id.family().to_string().as_str())
        {
            problems.push(CatalogueProblem::Misplaced {
                id,
                // The problem outlives the catalogue it is found in.
                folder: folder.name.clone(),
            });
        }
        if scenario.run.is_empty() {
            problems.push(CatalogueProblem::NoRun { id });
        }
        if let BrokerSelection::Stacks(names) = &scenario.brokers {
            let unknown = names.iter().filter(|name| !self.stacks.iter().any(|stack| stack.name() == *name));
            problems.extend(unknown.map(|name| CatalogueProblem::UnknownStack {
                id,
                // The problem outlives the catalogue it is found in.
                stack: name.to_string(),
            }));
        }
        let manifests = scenario.manifests.values().chain(scenario.run.iter().flat_map(|run| run.manifests.values()));
        for manifest in manifests {
            let path = manifest.base.file(self.catalogue.folders());
            if let Err(problem) = parse_json5(&path) {
                problems.push(CatalogueProblem::File { id, problem });
            }
        }
        let run_steps = scenario.run.iter().flat_map(|run| {
            let concurrent = match &run.action {
                RunAction::Command(command) => command.concurrent.iter().flat_map(|concurrent| concurrent.steps.iter()).collect::<Vec<_>>(),
                RunAction::Request(_) => Vec::new(),
            };
            run.before.iter().chain(concurrent)
        });
        for step in scenario.load.iter().chain(run_steps) {
            problems.extend(self.step_problems(folder, step));
        }
        for (number, run) in scenario.run.iter().enumerate() {
            let number = number + 1;
            if run.expect.ld.is_some() && !scenario.services.contains(&Service::Ld) {
                problems.push(CatalogueProblem::ServiceUnnamed { id, service: Service::Ld });
            }
            if run.expect.ids.is_some() && matches!(run.expect.exit, ExitExpectation::Status(status) if status != 0) {
                problems.push(CatalogueProblem::IdsOfFailingRun { id, run: number });
            }
            match &run.action {
                RunAction::Command(command) => problems.extend(command_problems(scenario, number, run, command)),
                RunAction::Request(_) => {
                    if !run.expect.reads_only_the_stack() {
                        problems.push(CatalogueProblem::RequestExpectsCommand { id, run: number });
                    }
                }
            }
            let compared = [
                run.expect.files.as_ref().and_then(|files| match files {
                    FilesExpectation::SameAs(other) => Some((*other, SnapshotKind::Files)),
                    FilesExpectation::Empty | FilesExpectation::Snapshot(_) => None,
                }),
                run.expect.requests.as_ref().and_then(|requests| match requests {
                    RequestsExpectation::SameAs(other) => Some((*other, SnapshotKind::Requests)),
                    RequestsExpectation::Snapshot(_)
                    | RequestsExpectation::Exactly(_)
                    | RequestsExpectation::EndsWith(_)
                    | RequestsExpectation::Excludes(_)
                    | RequestsExpectation::Includes(_)
                    | RequestsExpectation::Apart(_)
                    | RequestsExpectation::SecondAfter(_) => None,
                }),
            ];
            for (other, kind) in compared.into_iter().flatten() {
                if self.catalogue.scenario(other).and_then(|other| snapshot_named(other, kind)).is_none() {
                    problems.push(CatalogueProblem::NothingToCompare { id, other, kind });
                }
            }
        }
        problems
    }

    /// The problems of one step: a dataset or a script it names that is not there or does not parse.
    fn step_problems(&self, folder: &ScenarioFolder, step: &Step) -> Vec<CatalogueProblem> {
        let id = folder.scenario.id;
        let datasets: Vec<&DatasetName> = match step {
            Step::Dataset(load) => vec![load.name()],
            Step::Entities(step) => vec![&step.from],
            Step::Batch(step) => vec![&step.from],
            Step::Attributes(step) => vec![&step.from],
            Step::Ngsiv1(step) => vec![&step.from],
            Step::Mongo(_)
            | Step::Delete(_)
            | Step::Registration(_)
            | Step::Index(_)
            | Step::Request(_)
            | Step::Stub(_)
            | Step::RemoveStubs(_)
            | Step::LdTenant(_)
            | Step::Restart(_)
            | Step::Command(_)
            | Step::Snapshot(_)
            | Step::Wait(_) => Vec::new(),
        };
        let mut problems: Vec<CatalogueProblem> = datasets
            .into_iter()
            .filter_map(|name| Dataset::read(self.catalogue.folders(), name).err())
            .map(|problem| CatalogueProblem::File { id, problem })
            .collect();
        if matches!(step, Step::LdTenant(_)) && !folder.scenario.services.contains(&Service::Ld) {
            problems.push(CatalogueProblem::ServiceUnnamed { id, service: Service::Ld });
        }
        if let Step::Restart(service) = step {
            if folder.scenario.serial != Concurrency::Serial {
                problems.push(CatalogueProblem::RestartNotSerial { id });
            }
            if *service != Service::Orion && !folder.scenario.services.contains(service) {
                problems.push(CatalogueProblem::ServiceUnnamed { id, service: *service });
            }
        }
        if let Step::Mongo(mongo) = step {
            let script = match &mongo.script {
                MongoScript::Dataset(name) => Some(name.mongo_form(self.catalogue.folders())),
                MongoScript::File(file) => Some(folder.folder.join(file)),
                MongoScript::Eval(_) => None,
            };
            if let Some(path) = script.filter(|script| !script.is_file()) {
                problems.push(CatalogueProblem::ScriptMissing { id, path });
            }
        }
        problems
    }

    /// Snapshot files no scenario names on any stack it runs on.
    fn unreferenced_snapshots(&self) -> Vec<CatalogueProblem> {
        self.catalogue
            .scenarios()
            .iter()
            .flat_map(|folder| {
                let scenario = &folder.scenario;
                let referenced: BTreeSet<_> = self
                    .stacks
                    .iter()
                    .filter(|stack| scenario.brokers.admits(stack))
                    .flat_map(|stack| {
                        let place = SnapshotPlace::new(&folder.folder, stack.traits().snapshot_suffix(&scenario.snapshot_by));
                        scenario
                            .run
                            .iter()
                            .flat_map(|run| run.expect.snapshot_names())
                            .map(|name| place.file(name))
                            .collect::<Vec<_>>()
                    })
                    .collect();
                let stored = read_dir(folder.folder.join("snapshots"))
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.extension().is_some_and(|extension| extension == "snap"));
                stored
                    .filter(|path| !referenced.contains(path))
                    .map(|path| CatalogueProblem::Unreferenced { id: scenario.id, path })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Stacks whose compose file does not name the project their descriptor names.
    fn stack_problems(&self) -> Vec<CatalogueProblem> {
        self.stacks
            .iter()
            .filter(|stack| {
                let [own, _] = stack.compose_files();
                read_to_string(own).map_or(true, |text| !text.lines().any(|line| line == format!("name: {}", stack.project())))
            })
            .map(|stack| CatalogueProblem::ProjectUnnamed {
                stack: stack.name().to_string(),
            })
            .collect()
    }
}

/// The problems of the run `number` of `scenario`, which runs `command`: an expectation of its exit
/// status alone, a journal or a retry rule it reads without the recorder or the restart it needs,
/// and a service it reads through that the scenario does not name.
fn command_problems(scenario: &Scenario, number: usize, run: &ScenarioRun, command: &CommandAction) -> Vec<CatalogueProblem> {
    let id = scenario.id;
    let mut problems = Vec::new();
    if !run.expect.asserts_beyond_exit() {
        problems.push(CatalogueProblem::ExitAlone { id, run: number });
    }
    let by_retry_rule = run.expect.exit == ExitExpectation::Rule(ExitRule::ByRetryRule);
    if (run.expect.requests.is_some() || by_retry_rule) && command.via != Via::Recorder {
        problems.push(CatalogueProblem::RequestsWithoutRecorder { id, run: number });
    }
    let restarts_orion = command
        .concurrent
        .iter()
        .flat_map(|concurrent| concurrent.steps.iter())
        .any(|step| *step == Step::Restart(Service::Orion));
    if by_retry_rule && !restarts_orion {
        problems.push(CatalogueProblem::RetryRuleWithoutRestart { id, run: number });
    }
    let needed = match command.via {
        Via::Orion => None,
        Via::Recorder => Some(Service::Recorder),
        Via::OrionSingle => Some(Service::OrionSingle),
    };
    if let Some(service) = needed.filter(|service| !scenario.services.contains(service)) {
        problems.push(CatalogueProblem::ServiceUnnamed { id, service });
    }
    problems
}

/// The id a scenario's folder is named after, the part of its name before the first `-`.
fn named_id(folder: &ScenarioFolder) -> &str {
    folder.name.split_once('-').map_or(folder.name.as_str(), |(id, _)| id)
}

/// Whether `path` is a JSON5 document, its placeholders left as they are.
fn parse_json5(path: &Path) -> Result<(), FormatError> {
    let text = read_to_string(path).map_err(|source| FormatError::Unreadable {
        path: path.to_path_buf(),
        source,
    })?;
    serde_json5::from_str::<serde_json::Value>(&text)
        .map(drop)
        .map_err(|source| FormatError::Unparsable {
            path: path.to_path_buf(),
            document: Document::Manifest,
            source,
        })
}

#[cfg(test)]
mod tests {
    use crate::{catalogue::Catalogue, catalogue_check::CheckedCatalogue, stack::Stack, suite_folders::SuiteFolders};

    #[test]
    fn every_scenario_dataset_stack_and_snapshot_of_the_suite_is_whole() {
        let folders = SuiteFolders::of_crate();
        // The catalogue owns its folders, and the stacks are read from the same ones.
        let catalogue = Catalogue::read(folders.clone()).unwrap();
        let checked = CheckedCatalogue {
            catalogue: &catalogue,
            stacks: Stack::every(&folders).unwrap(),
        };

        let problems: Vec<String> = checked.problems().iter().map(ToString::to_string).collect();

        assert!(problems.is_empty(), "the catalogue has problems:\n{}", problems.join("\n"));
    }
}
