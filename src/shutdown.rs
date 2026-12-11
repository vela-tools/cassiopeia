use crate::error::Result;
use std::sync::atomic::{AtomicBool, Ordering};

/// The process-wide shutdown flag. Pipeline stages poll it to stop between batches.
static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Whether a stop signal arrived while a command ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopSignal {
    /// None arrived: the command ran to its end.
    NotReceived,
    /// One arrived, and the command ended at its next stopping point instead of finishing its work.
    Received,
}

impl StopSignal {
    /// Whether `flag`, a shutdown flag the signal handler raises, has been raised.
    fn of(flag: &AtomicBool) -> StopSignal {
        if flag.load(Ordering::SeqCst) {
            StopSignal::Received
        } else {
            StopSignal::NotReceived
        }
    }
}

/// Installs the handler that requests a graceful shutdown on SIGINT (Ctrl+C), on SIGTERM, which
/// `docker stop`, Kubernetes and systemd send, and on SIGHUP, which a closed terminal sends, and
/// returns the shutdown flag it raises.
///
/// All three raise the one shutdown flag, so a run stops at the same points whichever arrives. The
/// handler replaces each signal's default action of ending the process, so only a command that polls
/// the flag calls this, once: every other command keeps the default action and ends at once.
pub fn watch_stop_signals() -> Result<&'static AtomicBool> {
    ctrlc::set_handler(|| SHUTDOWN_REQUESTED.store(true, Ordering::SeqCst))?;

    Ok(&SHUTDOWN_REQUESTED)
}

/// Whether a stop signal arrived while the command ran.
///
/// A stopped command still exits with success, since a stop is no failure, but it did not finish
/// what it was asked to do. Only a command that watches stop signals can see one: every other
/// command ends at once on a signal, and never asks.
pub fn stop_signal() -> StopSignal {
    StopSignal::of(&SHUTDOWN_REQUESTED)
}

#[cfg(test)]
mod tests {
    use crate::shutdown::StopSignal;
    use pretty_assertions::assert_eq;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn a_flag_still_lowered_means_no_stop_signal_arrived() {
        assert_eq!(StopSignal::of(&AtomicBool::new(false)), StopSignal::NotReceived);
    }

    #[test]
    fn a_raised_flag_means_a_stop_signal_arrived() {
        assert_eq!(StopSignal::of(&AtomicBool::new(true)), StopSignal::Received);
    }
}
