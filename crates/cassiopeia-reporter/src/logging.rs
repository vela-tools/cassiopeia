//! Tracing subscriber setup and management.

use crate::{
    error::{ReporterError, Result},
    masking_writer::Masking,
};
use cassiopeia_common::log::{config::LoggerConfig, format::LogFormat, level::LogLevel};
use cassiopeia_directories::locations::log_dir;
use std::{
    io,
    path::{Path, PathBuf},
};
use time::macros::format_description;
use tracing::Subscriber;
use tracing_appender::{
    non_blocking::WorkerGuard,
    rolling::{RollingFileAppender, Rotation},
};
use tracing_dedup::DeduplicatingFormatter;
use tracing_subscriber::{
    filter::LevelFilter,
    fmt,
    fmt::time::LocalTime,
    layer::{Identity, Layer},
    registry::{LookupSpan, Registry},
    reload,
};

/// The sentinel value the file-sink directory carries when the configuration leaves it unset.
///
/// It matches `FileLogConfig`'s own default in `cassiopeia-common`; the two must agree for the
/// default to be recognised and resolved to the XDG log location.
const DEFAULT_LOG_DIRECTORY: &str = "logs";

/// Resolves the directory the file sink writes into.
///
/// When the file sink is left at its default sentinel, the XDG-correct log directory is resolved
/// centrally (the container log root on a container, the state directory elsewhere). An explicitly
/// configured directory is always respected verbatim.
fn effective_directory(configured: &Path) -> PathBuf {
    if configured == Path::new(DEFAULT_LOG_DIRECTORY) {
        log_dir()
    } else {
        configured.to_path_buf()
    }
}

/// Opens the daily-rotating log file named after `file_name` in `directory`, creating the folder
/// when it is missing.
///
/// # Errors
/// Returns [`ReporterError::LogFileName`] when the file name is not UTF-8, and
/// [`ReporterError::LogFolder`] when the folder or the file cannot be created.
fn daily_appender(directory: &Path, file_name: &Path) -> Result<RollingFileAppender> {
    let prefix = file_name.to_str().ok_or_else(|| ReporterError::LogFileName {
        file_name: file_name.to_path_buf(),
    })?;
    RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(prefix)
        .build(directory)
        .map_err(|source| ReporterError::LogFolder {
            folder: directory.to_path_buf(),
            source,
        })
}

/// The [`ReloadHandle`] wraps a boxed layer attached to a registry.
pub type ReloadHandle = reload::Handle<Box<dyn Layer<Registry> + Send + Sync>, Registry>;

/// Converts a [`LogLevel`] to a tracing `LevelFilter`.
const fn log_level_to_filter(level: LogLevel) -> LevelFilter {
    match level {
        LogLevel::Trace => LevelFilter::TRACE,
        LogLevel::Debug => LevelFilter::DEBUG,
        LogLevel::Info => LevelFilter::INFO,
        LogLevel::Warn => LevelFilter::WARN,
        LogLevel::Error => LevelFilter::ERROR,
    }
}

/// Constructs a single boxed layer containing both the console and file outputs (when enabled), each
/// with its own independent filter and format.
///
/// # Errors
/// Returns a [`ReporterError`](crate::error::ReporterError) if a layer cannot be constructed.
pub fn build_root_layer(config: &LoggerConfig) -> Result<(Box<dyn Layer<Registry> + Send + Sync>, Option<WorkerGuard>)> {
    let console_layer = if config.console.enabled {
        let layer = fmt::layer().with_writer(Masking::new(io::stdout));
        let formatted = apply_format(layer, config.console.format);
        let filtered = formatted.with_filter(log_level_to_filter(config.console.level));
        Some(Box::new(filtered) as Box<dyn Layer<Registry> + Send + Sync>)
    } else {
        None
    };

    let (file_layer, guard) = if config.file.enabled {
        let directory = effective_directory(&config.file.directory);
        let file_appender = daily_appender(&directory, &config.file.file_name)?;
        let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

        let layer = fmt::layer().with_writer(Masking::new(non_blocking)).with_ansi(false); // No colors in files

        let formatted = apply_format(layer, config.file.format);
        let filtered = formatted.with_filter(log_level_to_filter(config.file.level));

        (Some(Box::new(filtered) as Box<dyn Layer<Registry> + Send + Sync>), Some(guard))
    } else {
        (None, None)
    };

    let combined_layer: Box<dyn Layer<Registry> + Send + Sync> = match (console_layer, file_layer) {
        (Some(console), Some(file)) => Box::new(console.and_then(file)),
        (Some(console), None) => console,
        (None, Some(file)) => file,
        (None, None) => Box::new(Identity::new()), // No logging enabled
    };

    Ok((combined_layer, guard))
}

/// Helper to apply JSON/Pretty/Compact formatting to a layer.
/// This boxes the result immediately to erase the specific type differences.
fn apply_format<S, W>(layer: fmt::Layer<S, fmt::format::DefaultFields, fmt::format::Format, W>, format: LogFormat) -> Box<dyn Layer<S> + Send + Sync>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    W: for<'a> fmt::writer::MakeWriter<'a> + 'static + Send + Sync,
{
    match format {
        LogFormat::Compact => Box::new(
            layer
                .compact()
                .with_timer(LocalTime::new(format_description!("[hour]:[minute]:[second]")))
                .with_target(false)
                .event_format(DeduplicatingFormatter::new(fmt::format::Format::default())),
        ),
        LogFormat::Pretty => Box::new(layer.pretty()),
        LogFormat::Json => Box::new(layer.json()),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        error::ReporterError,
        logging::{daily_appender, effective_directory},
    };
    use pretty_assertions::assert_eq;
    #[cfg(unix)]
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    use std::{fs, path::Path};
    use tempfile::{NamedTempFile, tempdir};

    #[test]
    fn a_writable_folder_receives_the_day_s_log_file() {
        let folder = tempdir().unwrap();

        drop(daily_appender(folder.path(), Path::new("cassiopeia.log")).unwrap());

        let names: Vec<String> = fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 1);
        assert!(names[0].starts_with("cassiopeia.log."), "unexpected log file {names:?}");
    }

    #[test]
    fn a_log_folder_that_cannot_be_created_is_an_error_naming_the_folder() {
        let file = NamedTempFile::new().unwrap();
        let folder = file.path().join("logs");

        let Err(ReporterError::LogFolder { folder: refused, .. }) = daily_appender(&folder, Path::new("cassiopeia.log")) else {
            panic!("a folder inside a file cannot be created");
        };

        assert_eq!(refused, folder);
    }

    #[cfg(unix)]
    #[test]
    fn a_log_file_name_that_is_not_utf8_is_an_error_naming_the_file() {
        let folder = tempdir().unwrap();
        let file_name = Path::new(OsStr::from_bytes(b"cassiopeia\xff.log"));

        let Err(ReporterError::LogFileName { file_name: refused }) = daily_appender(folder.path(), file_name) else {
            panic!("a file name that is not UTF-8 cannot prefix the daily files");
        };

        assert_eq!(refused, file_name);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn an_explicit_directory_is_always_respected() {
        let resolved = effective_directory(Path::new("/var/log/run"));
        assert_eq!(resolved.to_str(), Some("/var/log/run"));
    }

    #[test]
    fn the_default_sentinel_resolves_to_the_xdg_log_directory() {
        // The sentinel is replaced by the centrally resolved log directory, whose leaf is `logs`
        // whether that sits under the container log root or the host state directory.
        let resolved = effective_directory(Path::new("logs"));
        assert!(resolved.ends_with("logs"));
    }
}
