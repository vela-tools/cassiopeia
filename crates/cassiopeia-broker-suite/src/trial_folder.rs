//! A trial's folder: the configuration, the cursors, the schemas, the output and every file the trial
//! writes, kept after the trial so a failure can be read, and emptied when it starts again.

use crate::{
    harness_error::{HarnessError, IoAction},
    scenario_id::ScenarioId,
    stack::StackName,
};
use std::{
    env::var_os,
    ffi::OsString,
    fs::{create_dir_all, remove_dir_all, write},
    path::{Path, PathBuf},
};

/// The folders of a trial the binary keeps its state in, each set by an environment variable.
const STATE_FOLDERS: [(&str, &str); 3] = [
    ("CASSIOPEIA_CURSORS__FOLDER", "cursors"),
    ("CASSIOPEIA_SCHEMAS__FOLDER", "schemas"),
    ("CASSIOPEIA_MAPPINGS__FOLDER", "mappings"),
];

/// A trial's folder.
#[derive(Debug, Clone)]
pub(crate) struct TrialFolder {
    root: PathBuf,
}

impl TrialFolder {
    /// The folder of the trial of `scenario` on `stack` under `trials`, emptied and made again with
    /// an empty configuration file and the folders the binary writes into.
    pub(crate) fn prepare(trials: &Path, stack: &StackName, scenario: ScenarioId) -> Result<TrialFolder, HarnessError> {
        let root = trials.join(stack.as_ref()).join(scenario.to_string());
        if root.exists() {
            remove_dir_all(&root).map_err(|source| HarnessError::Io {
                action: IoAction::Remove,
                // The failure outlives the folder it names.
                path: root.clone(),
                source,
            })?;
        }
        let folder = TrialFolder { root };
        let created = STATE_FOLDERS
            .iter()
            .map(|(_, name)| folder.root.join(name))
            .chain([folder.home(), folder.temporary()]);
        for path in created {
            create_dir_all(&path).map_err(|source| HarnessError::Io {
                action: IoAction::Create,
                path,
                source,
            })?;
        }
        write(folder.config_file(), "").map_err(|source| HarnessError::Io {
            action: IoAction::Write,
            path: folder.config_file(),
            source,
        })?;
        Ok(folder)
    }

    /// The folder itself.
    pub(crate) fn path(&self) -> &Path {
        &self.root
    }

    /// The output folder of the run `run`, from 1, which `{out}` names: `out-<run>`, one of its own
    /// for each run, so what a run writes is told apart from what an earlier one wrote. A run that
    /// writes nothing leaves it unmade.
    pub(crate) fn out(&self, run: usize) -> PathBuf {
        self.root.join(format!("out-{run}"))
    }

    /// The configuration file every command is given with `-c`.
    pub(crate) fn config_file(&self) -> PathBuf {
        self.root.join("cassiopeia.toml")
    }

    /// The home folder of every command, so nothing reads or writes the user's own.
    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    /// The temporary folder of every command, where a read writes its snapshots.
    fn temporary(&self) -> PathBuf {
        self.root.join("tmp")
    }

    /// The whole environment of a command run in the trial: the search path alone of the harness's
    /// own, a home and a temporary folder in the trial's folder, every folder the binary keeps state
    /// in, and no colour.
    pub(crate) fn environment(&self) -> Vec<(OsString, OsString)> {
        let search_path = var_os("PATH").map(|path| (OsString::from("PATH"), path));
        let folders = STATE_FOLDERS
            .iter()
            .map(|(variable, name)| (OsString::from(variable), self.root.join(name).into_os_string()));
        let own = [
            (OsString::from("HOME"), self.home().into_os_string()),
            (OsString::from("TMPDIR"), self.temporary().into_os_string()),
            (OsString::from("NO_COLOR"), OsString::from("1")),
        ];
        search_path.into_iter().chain(folders).chain(own).collect()
    }
}
