//! Global access to the reporter and logger instances.

use crate::{
    backend::noop::NoopReporter,
    error::{ReporterError, Result},
    reporter::Reporter,
};
use once_cell::sync::OnceCell;
use parking_lot::Mutex;
use tracing_appender::non_blocking::WorkerGuard;

/// The fallback reporter returned by [`reporter`] before the real one is installed.
static NOOP_REPORTER: NoopReporter = NoopReporter::new();

/// Global reporter instance
static REPORTER: OnceCell<Box<dyn Reporter>> = OnceCell::new();

/// Global worker guard for the file appender
static GLOBAL_GUARD: OnceCell<Mutex<Option<WorkerGuard>>> = OnceCell::new();

/// Initializes the global reporter, together with the guard of the log file it writes, if any.
///
/// This should only be called once.
///
/// # Errors
/// Returns [`ReporterError::AlreadyInitialized`] if the global reporter was already installed.
pub fn init(reporter: Box<dyn Reporter>, worker_guard: Option<WorkerGuard>) -> Result<()> {
    REPORTER.set(reporter).map_err(|_| ReporterError::AlreadyInitialized)?;
    GLOBAL_GUARD.set(Mutex::new(worker_guard)).map_err(|_| ReporterError::AlreadyInitialized)?;
    Ok(())
}

/// Returns a reference to the global reporter.
///
/// Falls back to a [`NoopReporter`] when no reporter has been installed, so callers never need to
/// handle an uninitialized reporter. Use [`try_reporter`] to distinguish the two.
#[must_use]
pub fn reporter() -> &'static dyn Reporter {
    REPORTER.get().map_or(&NOOP_REPORTER as &dyn Reporter, |reporter| reporter.as_ref())
}

/// Try to get a reference to the global reporter.
///
/// Returns `None` if the reporter has not been initialized yet.
#[must_use]
pub fn try_reporter() -> Option<&'static dyn Reporter> {
    REPORTER.get().map(|reporter| &**reporter)
}

/// Writes the lines still waiting for the log file and closes it.
///
/// The file sink hands each line to a worker thread, and a process that ends without this call can
/// stop that thread before it writes the last lines. Call it once, as the process ends: nothing is
/// written to the file after it. Without a log file it does nothing.
pub fn close_log_file() {
    if let Some(guard) = GLOBAL_GUARD.get() {
        // Dropping the guard waits for the worker to write every line it was handed.
        drop(guard.lock().take());
    }
}

#[cfg(test)]
mod tests {
    use crate::global::{close_log_file, reporter, try_reporter};

    #[test]
    fn the_global_reporter_is_always_available() {
        // Falls back to the no-op reporter when nothing is installed; never panics.
        reporter().info("ok");
    }

    #[test]
    fn closing_the_log_file_before_a_reporter_is_installed_does_nothing() {
        close_log_file();

        assert!(try_reporter().is_none());
    }

    #[test]
    fn try_reporter_is_none_until_a_reporter_is_installed() {
        // No test in this crate installs a global reporter, so this stays `None`.
        assert!(try_reporter().is_none());
    }
}
