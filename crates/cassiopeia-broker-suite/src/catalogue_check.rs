//! The check of every scenario, dataset, stack and snapshot of the suite, which runs with the
//! workspace's own tests, so a broken scenario fails a pull request rather than the weekly run.

use crate::{
    catalogue::{Catalogue, SnapshotKind, snapshot_named},
    catalogue_problem::CatalogueProblem,
    dataset::{Dataset, DatasetName},
    expectation::{Expectation, ExpectedDiagnostics, FilesExpectation, TextExpectation},
    format_error::{Document, FormatError},
    request_expectation::RequestsExpectation,
    scenario::ScenarioFolder,
    scenario_id::{Family, ScenarioId},
    scenario_run::{RunAction, Via},
    service::Service,
    snapshot_check::{SnapshotName, SnapshotPlace},
    stack::Stack,
    step::{MongoScript, Step},
};
use std::{
    collections::BTreeSet,
    fs::{read_dir, read_to_string},
    path::Path,
};
use strum::IntoEnumIterator;

/// The families built so far: each holds every scenario of the list, and every other family none.
const BUILT_FAMILIES: [Family; 2] = [Family::A, Family::B];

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

    /// Families built with a scenario missing or more, and families not built that hold any.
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
        let missing = Family::iter().flat_map(|family| {
            let built = BUILT_FAMILIES.contains(&family);
            (1..=family.size())
                .filter_map(move |number| ScenarioId::of(family, number).ok())
                .filter_map(move |id| match (built, found.contains(&id)) {
                    (true, false) => Some(CatalogueProblem::Missing { id }),
                    (false, true) => Some(CatalogueProblem::NotYetBuilt { id }),
                    (true, true) | (false, false) => None,
                })
                // The ids are checked against the families after the scenarios are read.
                .collect::<Vec<_>>()
        });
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
        let manifests = scenario.manifests.values().chain(scenario.run.iter().flat_map(|run| run.manifests.values()));
        for manifest in manifests {
            let path = manifest.base.file(self.catalogue.folders());
            if let Err(problem) = parse_json5(&path) {
                problems.push(CatalogueProblem::File { id, problem });
            }
        }
        let concurrent_steps = scenario.run.iter().flat_map(|run| match &run.action {
            RunAction::Command(command) => command.concurrent.iter().flat_map(|concurrent| concurrent.steps.iter()).collect::<Vec<_>>(),
            RunAction::Request(_) => Vec::new(),
        });
        for step in scenario.load.iter().chain(concurrent_steps) {
            problems.extend(self.step_problems(folder, step));
        }
        let mut names = BTreeSet::new();
        for (number, run) in scenario.run.iter().enumerate() {
            let number = number + 1;
            match &run.action {
                RunAction::Command(command) => {
                    if !asserts_beyond_exit(&run.expect) {
                        problems.push(CatalogueProblem::ExitAlone { id, run: number });
                    }
                    if run.expect.requests.is_some() && command.via != Via::Recorder {
                        problems.push(CatalogueProblem::RequestsWithoutRecorder { id, run: number });
                    }
                    let needed = match command.via {
                        Via::Orion => None,
                        Via::Recorder => Some(Service::Recorder),
                        Via::OrionSingle => Some(Service::OrionSingle),
                    };
                    if let Some(service) = needed.filter(|service| !scenario.services.contains(service)) {
                        problems.push(CatalogueProblem::ServiceUnnamed { id, service });
                    }
                }
                RunAction::Request(_) => {
                    if !reads_only_the_stack(&run.expect) {
                        problems.push(CatalogueProblem::RequestExpectsCommand { id, run: number });
                    }
                }
            }
            for name in snapshot_names(&run.expect) {
                if !names.insert(name) {
                    problems.push(CatalogueProblem::SnapshotTwice { id, name: name.to_string() });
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
                    | RequestsExpectation::Excludes(_) => None,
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
            Step::Mongo(_) | Step::Delete(_) | Step::Registration(_) | Step::Index(_) | Step::Request(_) | Step::Stub(_) | Step::Wait(_) => Vec::new(),
        };
        let mut problems: Vec<CatalogueProblem> = datasets
            .into_iter()
            .filter_map(|name| Dataset::read(self.catalogue.folders(), name).err())
            .map(|problem| CatalogueProblem::File { id, problem })
            .collect();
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
                            .flat_map(|run| snapshot_names(&run.expect))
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

/// Whether no stack is expected to count any reason.
fn names_no_reason(diagnostics: &ExpectedDiagnostics) -> bool {
    match diagnostics {
        ExpectedDiagnostics::Always(codes) => codes.is_empty(),
        ExpectedDiagnostics::ByTraits(entries) => entries.iter().all(|entry| entry.codes.is_empty()),
    }
}

/// Whether the expectation asserts something beyond the exit status, as every command's must.
fn asserts_beyond_exit(expect: &Expectation) -> bool {
    !names_no_reason(&expect.diagnostics)
        || expect.stdout.is_some()
        || expect.stderr.is_some()
        || expect.files.is_some()
        || expect.requests.is_some()
        || expect.provider.is_some()
}

/// Whether the expectation reads only what a stack holds, as a run of a request's must: no exit
/// status, diagnostics, output or files, which only a command has.
fn reads_only_the_stack(expect: &Expectation) -> bool {
    expect.exit == 0 && names_no_reason(&expect.diagnostics) && expect.stdout.is_none() && expect.stderr.is_none() && expect.files.is_none()
}

/// The names of the snapshots the expectation compares with.
fn snapshot_names(expect: &Expectation) -> Vec<&SnapshotName> {
    let texts = [&expect.stdout, &expect.stderr].into_iter().flatten().filter_map(|text| match text {
        TextExpectation::Snapshot(name) => Some(name),
        TextExpectation::Contains(_) => None,
    });
    let files = expect.files.iter().filter_map(|files| match files {
        FilesExpectation::Snapshot(name) => Some(name),
        FilesExpectation::Empty | FilesExpectation::SameAs(_) => None,
    });
    let requests = expect.requests.iter().filter_map(|requests| match requests {
        RequestsExpectation::Snapshot(name) => Some(name),
        RequestsExpectation::SameAs(_) | RequestsExpectation::Exactly(_) | RequestsExpectation::EndsWith(_) | RequestsExpectation::Excludes(_) => None,
    });
    texts.chain(files).chain(requests).collect()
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
    use crate::{
        catalogue::Catalogue,
        catalogue_check::{CheckedCatalogue, asserts_beyond_exit, reads_only_the_stack, snapshot_names},
        expectation::Expectation,
        stack::Stack,
        suite_folders::SuiteFolders,
    };
    use pretty_assertions::assert_eq;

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

    #[test]
    fn an_expectation_names_its_snapshots_and_what_it_compares_with() {
        let expectation: Expectation = serde_json5::from_str(
            r#"{
                exit: 1,
                diagnostics: ["ingest-source-unavailable"],
                stdout: { snapshot: "notes" },
                stderr: { contains: ["Orion 1.13.0"] },
                files: "empty",
                requests: { snapshot: "requests" },
            }"#,
        )
        .unwrap();

        assert_eq!(
            snapshot_names(&expectation).iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["notes", "requests"]
        );
        assert!(asserts_beyond_exit(&expectation));
        assert!(!reads_only_the_stack(&expectation));
    }

    #[test]
    fn an_expectation_of_the_exit_status_alone_asserts_nothing_more() {
        let expectation: Expectation = serde_json5::from_str("{ exit: 0 }").unwrap();

        assert!(!asserts_beyond_exit(&expectation));
        assert!(reads_only_the_stack(&expectation));
    }
}
