//! A stack: the compose file of one Orion release, the shared services beside it, and what the
//! descriptor beside the compose file says of them.

use crate::{
    broker_traits::BrokerTraits,
    format_error::{Document, FormatError},
    harness_error::HarnessError,
    scenario::Scenario,
    scenario_id::Family,
    suite_folders::SuiteFolders,
};
use derive_more::{AsRef, Display};
use semver::Version;
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs::{read_dir, read_to_string},
    path::{Path, PathBuf},
    process::Command,
    str::FromStr,
};
use thiserror::Error;

/// The name of a stack: the stem of its compose file and of its descriptor, such as `orion-4.7.0`.
#[derive(Debug, Display, AsRef, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
#[as_ref(str)]
pub(crate) struct StackName(String);

impl TryFrom<String> for StackName {
    type Error = StackNameError;

    fn try_from(text: String) -> Result<StackName, StackNameError> {
        StackName::from_str(&text)
    }
}

impl FromStr for StackName {
    type Err = StackNameError;

    fn from_str(text: &str) -> Result<StackName, StackNameError> {
        let legal = text.starts_with("orion-")
            && text
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'.' || byte == b'-');
        if legal {
            Ok(StackName(text.to_owned()))
        } else {
            Err(StackNameError { text: text.to_owned() })
        }
    }
}

/// A text that is no stack name.
#[derive(Debug, Error)]
#[error("`{text}` is no stack name, which starts with `orion-` and holds lowercase letters, digits, `.` and `-`")]
pub(crate) struct StackNameError {
    /// The text read.
    text: String,
}

/// The version of a stack's MongoDB, written as its major and minor release, such as `8.0`; only the
/// major release decides anything the suite depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub(crate) struct MongoDbVersion {
    major: u8,
}

impl MongoDbVersion {
    /// The major release.
    pub(crate) const fn major(self) -> u8 {
        self.major
    }

    /// The shell the MongoDB image carries: `mongo` before 6.0, `mongosh` from 6.0.
    pub(crate) const fn shell(self) -> MongoShell {
        if self.major >= 6 { MongoShell::Mongosh } else { MongoShell::Mongo }
    }
}

impl FromStr for MongoDbVersion {
    type Err = MongoDbVersionError;

    fn from_str(text: &str) -> Result<MongoDbVersion, MongoDbVersionError> {
        let unreadable = || MongoDbVersionError { text: text.to_owned() };
        let (major, minor) = text.split_once('.').ok_or_else(unreadable)?;
        minor.parse::<u8>().map_err(|_| unreadable())?;
        Ok(MongoDbVersion {
            major: major.parse().map_err(|_| unreadable())?,
        })
    }
}

impl TryFrom<String> for MongoDbVersion {
    type Error = MongoDbVersionError;

    fn try_from(text: String) -> Result<MongoDbVersion, MongoDbVersionError> {
        MongoDbVersion::from_str(&text)
    }
}

/// A text that is no MongoDB version.
#[derive(Debug, Error)]
#[error("`{text}` is no MongoDB version, which is a major and a minor release, such as `8.0`")]
pub(crate) struct MongoDbVersionError {
    /// The text read.
    text: String,
}

/// The shell of a MongoDB image, which runs the scripts of the `mongo` steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "lowercase")]
pub(crate) enum MongoShell {
    /// The legacy shell, the only one before MongoDB 6.0.
    Mongo,
    /// The shell of MongoDB 6.0 and later.
    Mongosh,
}

/// A compose project name: lowercase letters, digits and `-`, as each stack's compose file sets it.
#[derive(Debug, Display, AsRef, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
#[as_ref(str)]
pub(crate) struct ComposeProject(String);

impl TryFrom<String> for ComposeProject {
    type Error = ComposeProjectError;

    fn try_from(text: String) -> Result<ComposeProject, ComposeProjectError> {
        let legal = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if legal { Ok(ComposeProject(text)) } else { Err(ComposeProjectError { text }) }
    }
}

/// A text that is no compose project name.
#[derive(Debug, Error)]
#[error("`{text}` is no compose project name, which holds lowercase letters, digits and `-`")]
pub(crate) struct ComposeProjectError {
    /// The text read.
    text: String,
}

/// What the descriptor beside a stack's compose file says of it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct StackDescriptor {
    /// The Orion release the stack runs.
    release: Version,
    /// The compose project the stack's compose file names.
    project: ComposeProject,
    /// The MongoDB release Orion's own compose file names for that release.
    mongodb: MongoDbVersion,
    /// The families of scenarios the stack runs, for a stack that differs from another of its release
    /// only where they test it, such as Orion 4.7.0 without its request mutex, which runs the load and
    /// concurrency scenarios of family H; every family when `None`.
    #[serde(default)]
    families: Option<BTreeSet<Family>>,
}

/// A stack the suite can run against.
#[derive(Debug, Clone)]
pub(crate) struct Stack {
    name: StackName,
    descriptor: StackDescriptor,
    traits: BrokerTraits,
    compose_files: [PathBuf; 2],
}

impl Stack {
    /// Reads the stack `name` from the descriptor beside its compose file.
    pub(crate) fn read(folders: &SuiteFolders, name: StackName) -> Result<Stack, FormatError> {
        let path = folders.stacks().join(format!("{name}.json5"));
        // The failure owns the path, which the parse below still reads from.
        let text = read_to_string(&path).map_err(|source| FormatError::Unreadable { path: path.clone(), source })?;
        let descriptor: StackDescriptor = serde_json5::from_str(&text).map_err(|source| FormatError::Unparsable {
            path,
            document: Document::StackDescriptor,
            source,
        })?;
        let traits = BrokerTraits::of(&descriptor.release, descriptor.mongodb);
        let compose_files = [folders.stacks().join(format!("{name}.yaml")), folders.stacks().join("shared.yaml")];
        Ok(Stack {
            name,
            descriptor,
            traits,
            compose_files,
        })
    }

    /// Every stack whose descriptor is in the stacks folder, in the order of their names.
    pub(crate) fn every(folders: &SuiteFolders) -> Result<Vec<Stack>, FormatError> {
        let folder = folders.stacks();
        // A failure owns the folder's path, which every entry's failure names too.
        let entries = read_dir(&folder).map_err(|source| FormatError::Unreadable { path: folder.clone(), source })?;
        let mut names = Vec::new();
        for entry in entries {
            let path = entry.map_err(|source| FormatError::Unreadable { path: folder.clone(), source })?.path();
            if let Some(stem) = descriptor_stem(&path) {
                // The failure owns the path, which the stem is borrowed from.
                names.push(StackName::from_str(stem).map_err(|source| FormatError::StackName { path: path.clone(), source })?);
            }
        }
        names.sort();
        names.into_iter().map(|name| Stack::read(folders, name)).collect()
    }

    /// The stack's name.
    pub(crate) const fn name(&self) -> &StackName {
        &self.name
    }

    /// The Orion release the stack runs.
    pub(crate) const fn release(&self) -> &Version {
        &self.descriptor.release
    }

    /// What the stack's broker does.
    pub(crate) const fn traits(&self) -> &BrokerTraits {
        &self.traits
    }

    /// Whether the stack runs `scenario`: the stack runs the scenario's family, and the scenario's
    /// brokers admit the stack.
    pub(crate) fn runs(&self, scenario: &Scenario) -> bool {
        let family_runs = self
            .descriptor
            .families
            .as_ref()
            .is_none_or(|families| families.contains(&scenario.id.family()));
        family_runs && scenario.brokers.admits(self)
    }

    /// The compose project the stack runs under.
    pub(crate) const fn project(&self) -> &ComposeProject {
        &self.descriptor.project
    }

    /// The shell of the stack's MongoDB.
    pub(crate) const fn mongo_shell(&self) -> MongoShell {
        self.descriptor.mongodb.shell()
    }

    /// Runs `docker compose` for the stack's project and both its compose files with `arguments`, a
    /// subcommand such as `exec` or `restart` and its own arguments, and returns what it printed,
    /// its standard output then its standard error. `action` names the subcommand in a failure.
    pub(crate) fn run_compose<A: AsRef<OsStr>>(&self, action: &str, arguments: impl IntoIterator<Item = A>) -> Result<String, HarnessError> {
        let [own, shared] = &self.compose_files;
        let output = Command::new("docker")
            .arg("compose")
            .arg("-p")
            .arg(self.project().as_ref())
            .arg("-f")
            .arg(own)
            .arg("-f")
            .arg(shared)
            .args(arguments)
            .output()
            .map_err(|source| HarnessError::Spawn {
                program: "docker compose".to_owned(),
                source,
            })?;
        let printed = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        if output.status.success() {
            return Ok(printed);
        }
        Err(HarnessError::Compose {
            // The failure outlives the stack it names.
            project: self.project().clone(),
            action: action.to_owned(),
            status: output.status,
            output: printed,
        })
    }
}

// What the catalogue check, which runs with the tests alone, asks of a stack.
#[cfg(test)]
impl Stack {
    /// The compose files the stack is started from: its own and the shared one.
    pub(crate) const fn compose_files(&self) -> &[PathBuf; 2] {
        &self.compose_files
    }
}

/// The stack name a path names when it is a descriptor, `<stack>.json5`.
fn descriptor_stem(path: &Path) -> Option<&str> {
    let is_descriptor = path.extension().is_some_and(|extension| extension == "json5");
    is_descriptor.then(|| path.file_stem().and_then(|stem| stem.to_str())).flatten()
}

#[cfg(test)]
mod tests {
    use crate::{
        catalogue::Catalogue,
        scenario_id::Family,
        stack::{MongoDbVersion, MongoShell, Stack, StackName},
        suite_folders::SuiteFolders,
    };
    use pretty_assertions::assert_eq;
    use std::{collections::BTreeSet, str::FromStr};

    /// The families of the scenarios the stack `name` runs.
    fn families_run(catalogue: &Catalogue, name: &str) -> BTreeSet<Family> {
        let stack = Stack::read(&SuiteFolders::of_crate(), StackName::from_str(name).unwrap()).unwrap();
        catalogue
            .scenarios()
            .iter()
            .filter(|folder| stack.runs(&folder.scenario))
            .map(|folder| folder.scenario.id.family())
            .collect()
    }

    #[test]
    fn orion_4_7_0_without_its_request_mutex_runs_only_the_load_and_concurrency_scenarios() {
        let catalogue = Catalogue::read(SuiteFolders::of_crate()).unwrap();

        assert_eq!(families_run(&catalogue, "orion-4.7.0-mutex-none"), BTreeSet::from([Family::H]));
        assert!(families_run(&catalogue, "orion-4.7.0").len() > 1);
    }

    #[test]
    fn a_mongodb_from_6_0_carries_mongosh_and_an_older_one_mongo() {
        assert_eq!(MongoDbVersion::from_str("6.0").unwrap().shell(), MongoShell::Mongosh);
        assert_eq!(MongoDbVersion::from_str("4.4").unwrap().shell(), MongoShell::Mongo);
        assert!(MongoDbVersion::from_str("8").is_err());
    }

    #[test]
    fn a_stack_name_starts_with_orion() {
        assert!(StackName::from_str("orion-4.7.0-mutex-none").is_ok());
        assert!(StackName::from_str("shared").is_err());
    }

    #[test]
    fn every_stack_of_the_handoff_has_a_descriptor() {
        let names: Vec<String> = Stack::every(&SuiteFolders::of_crate())
            .unwrap()
            .iter()
            .map(|stack| stack.name().to_string())
            .collect();

        assert_eq!(
            names,
            [
                "orion-1.12.0",
                "orion-1.13.0",
                "orion-1.15.0",
                "orion-2.0.0",
                "orion-2.4.0",
                "orion-2.5.0",
                "orion-3.0.0",
                "orion-3.1.0",
                "orion-3.10.1",
                "orion-3.11.0",
                "orion-4.0.0",
                "orion-4.7.0",
                "orion-4.7.0-mutex-none",
            ]
        );
    }
}
