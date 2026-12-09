//! The signal a run sends to the command it runs, such as `SIGINT` once the read has asked for its
//! third page. The harness spawns the binary itself, so the signal reaches the binary and not `cargo`.

use crate::{
    concurrent_steps::{CommandState, Start, StartOutcome, command_state},
    harness_error::HarnessError,
    load::Loader,
    trial_failure::TrialCause,
};
#[cfg(unix)]
use nix::{
    errno::Errno,
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde::Deserialize;
use std::sync::atomic::AtomicBool;
use thiserror::Error;

/// A signal the harness sends to a command, by its POSIX name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, strum::Display)]
pub(crate) enum SignalName {
    /// `SIGINT`, which Ctrl+C sends.
    #[serde(rename = "SIGINT")]
    #[strum(serialize = "SIGINT")]
    Interrupt,
    /// `SIGTERM`, which `kill`, `docker stop` and systemd send.
    #[serde(rename = "SIGTERM")]
    #[strum(serialize = "SIGTERM")]
    Terminate,
}

/// A signal sent to the command once its start comes.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct SignalSend {
    /// The signal.
    pub(crate) send: SignalName,
    /// What the harness waits for before it sends it.
    pub(crate) start: Start,
}

/// Why a signal could not be sent.
#[derive(Debug, Error)]
pub(crate) enum SignalError {
    /// The command's process id does not fit the host's.
    #[error("the process id {pid} is out of range")]
    PidOutOfRange {
        /// The process id.
        pid: u32,
    },
    /// The host refused to send it.
    #[cfg(unix)]
    #[error("the host refused to send it")]
    Refused(#[from] Errno),
    /// The host sends no POSIX signal.
    #[cfg(not(unix))]
    #[error("this host sends no POSIX signal")]
    Unsupported,
}

impl SignalSend {
    /// Waits for the start, then sends the signal to the process `pid`; fails when the command ends
    /// before the start comes. The command is checked to run just before the signal is sent, so a
    /// command that ended meanwhile is not signalled.
    pub(crate) fn run(&self, loader: &Loader<'_>, pid: u32, running: &AtomicBool) -> Result<(), TrialCause> {
        let came = self.start.wait(loader, running)? == StartOutcome::Came && command_state(running) == CommandState::Running;
        if !came {
            return Err(self.start.never_came());
        }
        send(pid, self.send).map_err(|source| HarnessError::Signal { signal: self.send, source }.into())
    }
}

/// Sends `signal` to the process `pid`.
#[cfg(unix)]
fn send(pid: u32, signal: SignalName) -> Result<(), SignalError> {
    let raw = i32::try_from(pid).map_err(|_| SignalError::PidOutOfRange { pid })?;
    let signal = match signal {
        SignalName::Interrupt => Signal::SIGINT,
        SignalName::Terminate => Signal::SIGTERM,
    };
    Ok(kill(Pid::from_raw(raw), signal)?)
}

/// Sends `signal` to the process `pid`, which a host without POSIX signals cannot.
#[cfg(not(unix))]
fn send(_pid: u32, _signal: SignalName) -> Result<(), SignalError> {
    Err(SignalError::Unsupported)
}

#[cfg(test)]
mod tests {
    use crate::signal::{SignalName, SignalSend};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_signal_is_named_as_posix_names_it_and_sent_once_its_start_comes() {
        let signal: SignalSend = serde_json5::from_str(r#"{ send: "SIGINT", start: { recorded: { url: "^/v2/entities\\?", count: 3 } } }"#).unwrap();

        assert_eq!((signal.send, signal.send.to_string()), (SignalName::Interrupt, "SIGINT".to_owned()));
        assert_eq!(signal.start.to_string(), "3 journalled requests matching `^/v2/entities\\?`");
    }
}
