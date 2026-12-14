//! Fluent builder for creating and configuring reporters and loggers.

use crate::{
    backend::{
        terminal::{reporter::TerminalReporter, style},
        tracing::TracingReporter,
    },
    error::Result,
    global,
    log_file_warning::log_file_warning,
    logging::{LogFile, build_root_layer},
    middleware::dedup::DeduplicatingReporter,
    reporter::Reporter,
};
use cassiopeia_common::log::config::LoggerConfig;
use cassiopeia_diagnostic::verbosity::Verbosity;
use indicatif::ProgressDrawTarget;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

/// Which backend the reporter drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReporterMode {
    /// Interactive mode: draws indicatif progress bars and suppresses the tracing console output,
    /// keeping the log file.
    Terminal,
    /// Server mode: delegates to the tracing framework and enables its outputs.
    Tracing,
}

/// Builder for constructing and installing the global reporter.
pub struct ReporterBuilder {
    logger: LoggerConfig,
    mode: ReporterMode,
    verbosity: Verbosity,
}

impl Default for ReporterBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl ReporterBuilder {
    /// Creates a builder with default settings: terminal mode, concise output, default logging.
    #[must_use]
    pub fn new() -> ReporterBuilder {
        ReporterBuilder {
            logger: LoggerConfig::default(),
            mode: ReporterMode::Terminal,
            verbosity: Verbosity::Concise,
        }
    }

    /// Sets the reporter backend.
    #[must_use]
    pub const fn with_mode(mut self, mode: ReporterMode) -> Self {
        self.mode = mode;
        self
    }

    /// Loads the logging configuration for the reporter's tracing subscriber.
    #[must_use]
    pub fn with_logger(mut self, logger: LoggerConfig) -> Self {
        self.logger = logger;
        self
    }

    /// Sets how much of each diagnostic the reporter renders.
    #[must_use]
    pub const fn with_verbosity(mut self, verbosity: Verbosity) -> Self {
        self.verbosity = verbosity;
        self
    }

    /// Builds and installs the global reporter and its logging subscriber.
    ///
    /// The deduplicating middleware is always installed: it is what collapses a repeated failure into
    /// one line and what fills the run summary's reason table, so a run without it would both flood
    /// the terminal and lose the table.
    ///
    /// A log file that cannot be opened does not fail the install: the command runs without one, and
    /// the reporter warns about it once, here.
    ///
    /// # Errors
    /// Returns a [`ReporterError`](crate::error::ReporterError) if a progress-style template is
    /// invalid or the global reporter is already installed.
    pub fn init(mut self) -> Result<()> {
        // In Terminal mode, tracing console output is forced off, as its lines would break up the
        // progress bars the terminal backend draws. The log file stays as configured: it draws nothing
        // on the terminal.
        if self.mode == ReporterMode::Terminal {
            style::validate()?;
            self.logger.console.enabled = false;
        }

        let (root_layer, log_file) = build_root_layer(&self.logger);

        tracing_subscriber::registry().with(root_layer).init();

        let backend: Box<dyn Reporter> = match self.mode {
            ReporterMode::Terminal => Box::new(TerminalReporter::new(self.verbosity, ProgressDrawTarget::stderr())),
            ReporterMode::Tracing => Box::new(TracingReporter::new()),
        };

        let guard = match log_file {
            LogFile::Off => None,
            LogFile::Open(guard) => Some(guard),
            LogFile::Unavailable(error) => {
                // Straight to the backend, past the middleware's tally: the log file is no part of a
                // run's data, so a run summary does not count it. The subscriber is installed by now,
                // so the tracing backend's line reaches the console.
                backend.report(&log_file_warning(&error));
                None
            }
        };

        global::init(Box::new(DeduplicatingReporter::new(backend)), guard)
    }
}

#[cfg(test)]
mod tests {
    use crate::builder::{ReporterBuilder, ReporterMode};
    use cassiopeia_diagnostic::verbosity::Verbosity;
    use pretty_assertions::assert_eq;

    #[test]
    fn the_builder_defaults_to_terminal_mode_and_concise_output() {
        let builder = ReporterBuilder::new();

        assert_eq!(builder.mode, ReporterMode::Terminal);
        assert_eq!(builder.verbosity, Verbosity::Concise);
    }

    #[test]
    fn the_builder_records_mode_and_verbosity_overrides() {
        let builder = ReporterBuilder::new().with_mode(ReporterMode::Tracing).with_verbosity(Verbosity::Full);

        assert_eq!(builder.mode, ReporterMode::Tracing);
        assert_eq!(builder.verbosity, Verbosity::Full);
    }
}
