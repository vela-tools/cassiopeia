//! Running the binary under test in a trial's folder.

use crate::{
    harness_error::{HarnessError, IoAction},
    trial_failure::TrialCause,
    trial_folder::TrialFolder,
};
use std::{
    env::var_os,
    fs::write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread::scope,
};

/// The environment variable that names the binary under test.
const BINARY_VARIABLE: &str = "CASSIOPEIA_BIN";

/// The binary under test, an absolute path of a file.
#[derive(Debug, Clone)]
pub(crate) struct CassiopeiaBinary(PathBuf);

impl CassiopeiaBinary {
    /// The binary `CASSIOPEIA_BIN` names.
    pub(crate) fn from_environment() -> Result<CassiopeiaBinary, HarnessError> {
        let path = var_os(BINARY_VARIABLE).map(PathBuf::from).ok_or(HarnessError::Environment {
            variable: BINARY_VARIABLE,
            purpose: "the absolute path of the `cassiopeia` binary under test",
        })?;
        if path.is_absolute() && path.is_file() {
            Ok(CassiopeiaBinary(path))
        } else {
            Err(HarnessError::Binary { path })
        }
    }
}

/// How a command ended and what it printed.
#[derive(Debug, Clone)]
pub(crate) struct CommandOutcome {
    /// The exit status, `None` when a signal ended the command.
    pub(crate) status: Option<i32>,
    /// What it printed on its standard output.
    pub(crate) stdout: String,
    /// What it printed on its standard error.
    pub(crate) stderr: String,
}

/// Runs the binary with `-c` and the trial's configuration file before `arguments`, in the trial's
/// folder and environment, while `beside` runs on another thread with a flag that turns false once
/// the command has ended. The command, its output and its status are written into the trial's folder
/// as `run-<number>.*`.
pub(crate) fn run_command(
    binary: &CassiopeiaBinary,
    arguments: &[String],
    folder: &TrialFolder,
    number: usize,
    beside: impl FnOnce(&AtomicBool) -> Result<(), TrialCause> + Send,
) -> Result<CommandOutcome, TrialCause> {
    let log = |suffix: &str, text: &str| {
        let path = folder.path().join(format!("run-{number}.{suffix}.txt"));
        write(&path, text).map_err(|source| HarnessError::Io {
            action: IoAction::Write,
            path,
            source,
        })
    };
    log("command", &arguments.join(" "))?;
    let child = Command::new(&binary.0)
        .arg("-c")
        .arg(folder.config_file())
        .args(arguments)
        .current_dir(folder.path())
        .env_clear()
        .envs(folder.environment())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| HarnessError::Spawn {
            program: binary.0.display().to_string(),
            source,
        })?;
    let running = AtomicBool::new(true);
    let (output, concurrent) = scope(|threads| {
        let concurrent = threads.spawn(|| beside(&running));
        let output = child.wait_with_output();
        running.store(false, Ordering::SeqCst);
        (output, concurrent.join())
    });
    let output = output.map_err(|source| HarnessError::Wait { source })?;
    let outcome = CommandOutcome {
        status: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    };
    log("stdout", &outcome.stdout)?;
    log("stderr", &outcome.stderr)?;
    log("status", &output.status.to_string())?;
    concurrent.unwrap_or_else(|_| Err(HarnessError::ConcurrentPanicked.into()))?;
    Ok(outcome)
}
