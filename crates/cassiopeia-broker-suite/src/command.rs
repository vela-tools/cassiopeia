//! Running the binary under test in a trial's folder.

use crate::{
    harness_error::{HarnessError, IoAction},
    trial_failure::TrialCause,
    trial_folder::TrialFolder,
};
use derive_more::{AsRef, Display};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    env::var_os,
    fs::write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread::scope,
    time::{Duration, Instant},
};
use thiserror::Error;

/// The environment variable that names the binary under test.
const BINARY_VARIABLE: &str = "CASSIOPEIA_BIN";

/// The name of an environment variable a run sets for its command, such as `BROKER_SUITE_TOKEN`:
/// letters, digits and `_`, not starting with a digit, as a manifest reads one with `${NAME}`.
#[derive(Debug, Display, AsRef, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
#[as_ref(str)]
pub(crate) struct VariableName(String);

impl TryFrom<String> for VariableName {
    type Error = VariableNameError;

    fn try_from(text: String) -> Result<VariableName, VariableNameError> {
        let legal = text.bytes().next().is_some_and(|byte| !byte.is_ascii_digit()) && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
        if legal { Ok(VariableName(text)) } else { Err(VariableNameError { text }) }
    }
}

/// A text that is no name of an environment variable.
#[derive(Debug, Error)]
#[error("`{text}` is no name of an environment variable, which holds letters, digits and `_` and does not start with a digit")]
pub(crate) struct VariableNameError {
    /// The text read.
    text: String,
}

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
    /// How long it ran, from its start to its end.
    pub(crate) elapsed: Duration,
}

impl CommandOutcome {
    /// The exit status as a mismatch names it, or that a signal ended the command.
    pub(crate) fn status_text(&self) -> String {
        self.status.map_or_else(|| "a signal".to_owned(), |status| status.to_string())
    }
}

/// The name of the files a command is logged to in the trial's folder, such as `run-2` or `step-1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, derive_more::Display)]
pub(crate) enum LogName {
    /// The command of a run, from 1.
    #[display("run-{_0}")]
    Run(usize),
    /// A command run as a step, from 1 in the order the trial ran them.
    #[display("step-{_0}")]
    Step(usize),
}

/// Runs the binary with `-c` and the trial's configuration file before `arguments`, in the trial's
/// folder and environment with `variables` added, while `beside` runs on another thread with the
/// command's process id and a flag that turns false once the command has ended. The command, its
/// output and its status are written into the trial's folder as `<log_name>.*`, such as
/// `run-2.stderr.txt`.
pub(crate) fn run_command(
    binary: &CassiopeiaBinary,
    arguments: &[String],
    variables: &BTreeMap<VariableName, String>,
    folder: &TrialFolder,
    log_name: LogName,
    beside: impl FnOnce(u32, &AtomicBool) -> Result<(), TrialCause> + Send,
) -> Result<CommandOutcome, TrialCause> {
    let log = |suffix: &str, text: &str| {
        let path = folder.path().join(format!("{log_name}.{suffix}.txt"));
        write(&path, text).map_err(|source| HarnessError::Io {
            action: IoAction::Write,
            path,
            source,
        })
    };
    log("command", &arguments.join(" "))?;
    let started = Instant::now();
    let child = Command::new(&binary.0)
        .arg("-c")
        .arg(folder.config_file())
        .args(arguments)
        .current_dir(folder.path())
        .env_clear()
        .envs(folder.environment())
        .envs(variables.iter().map(|(name, value)| (name.as_ref(), value)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| HarnessError::Spawn {
            program: binary.0.display().to_string(),
            source,
        })?;
    let pid = child.id();
    let running = AtomicBool::new(true);
    let (output, concurrent) = scope(|threads| {
        let concurrent = threads.spawn(|| beside(pid, &running));
        let output = child.wait_with_output();
        let elapsed = started.elapsed();
        running.store(false, Ordering::SeqCst);
        (output.map(|output| (output, elapsed)), concurrent.join())
    });
    let (output, elapsed) = output.map_err(|source| HarnessError::Wait { source })?;
    let outcome = CommandOutcome {
        status: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        elapsed,
    };
    log("stdout", &outcome.stdout)?;
    log("stderr", &outcome.stderr)?;
    log("status", &output.status.to_string())?;
    concurrent.unwrap_or_else(|_| Err(HarnessError::ConcurrentPanicked.into()))?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use crate::command::VariableName;

    #[test]
    fn a_variable_name_is_letters_digits_and_underscores_not_led_by_a_digit() {
        assert!(VariableName::try_from("BROKER_SUITE_TOKEN".to_owned()).is_ok());
        assert!(VariableName::try_from("_token2".to_owned()).is_ok());
        assert!(VariableName::try_from("2TOKEN".to_owned()).is_err());
        assert!(VariableName::try_from("BROKER-TOKEN".to_owned()).is_err());
        assert!(VariableName::try_from(String::new()).is_err());
    }
}
