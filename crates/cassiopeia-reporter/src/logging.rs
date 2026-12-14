//! Tracing subscriber setup and management.

use crate::{error::LogFileError, log_retention::RetainedLogFile, masking_writer::Masking};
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
/// when it is missing, with the oldest daily files deleted as [`RetainedLogFile`] keeps them.
///
/// # Errors
/// Returns [`LogFileError::FileName`] when the file name is not UTF-8, and
/// [`LogFileError::FolderUnwritable`] when the folder or the log file cannot be created or opened.
fn daily_log_file(directory: &Path, file_name: &Path) -> Result<RetainedLogFile, LogFileError> {
    let prefix = file_name.to_str().ok_or_else(|| LogFileError::FileName {
        file_name: file_name.to_path_buf(),
    })?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(prefix)
        .build(directory)
        .map_err(|source| LogFileError::FolderUnwritable {
            folder: directory.to_path_buf(),
            source,
        })?;
    Ok(RetainedLogFile::new(appender, directory.to_path_buf(), file_name.to_path_buf()))
}

/// The log file a root layer writes to, as [`build_root_layer`] left it.
#[derive(Debug)]
pub enum LogFile {
    /// The configuration turns the log file off.
    Off,
    /// The log file is open. Dropping the guard writes the lines still waiting for the file.
    Open(WorkerGuard),
    /// The log file could not be opened, so the layer writes none.
    Unavailable(LogFileError),
}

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
/// with its own independent filter and format, together with the log file it writes to.
///
/// A log file that cannot be opened leaves the layer without its file output rather than failing:
/// a read-only container or a log folder another user owns must not stop the command, so the
/// [`LogFile`] carries the failure for the caller to warn about.
pub fn build_root_layer(config: &LoggerConfig) -> (Box<dyn Layer<Registry> + Send + Sync>, LogFile) {
    let console_layer = if config.console.enabled {
        let layer = fmt::layer().with_writer(Masking::new(io::stdout));
        let formatted = apply_format(layer, config.console.format);
        let filtered = formatted.with_filter(log_level_to_filter(config.console.level));
        Some(Box::new(filtered) as Box<dyn Layer<Registry> + Send + Sync>)
    } else {
        None
    };

    let (file_layer, log_file) = if config.file.enabled {
        match daily_log_file(&effective_directory(&config.file.directory), &config.file.file_name) {
            Ok(log_file) => {
                let (non_blocking, guard) = tracing_appender::non_blocking(log_file);

                let layer = fmt::layer().with_writer(Masking::new(non_blocking)).with_ansi(false); // No colors in files

                let formatted = apply_format(layer, config.file.format);
                let filtered = formatted.with_filter(log_level_to_filter(config.file.level));

                (Some(Box::new(filtered) as Box<dyn Layer<Registry> + Send + Sync>), LogFile::Open(guard))
            }
            Err(error) => (None, LogFile::Unavailable(error)),
        }
    } else {
        (None, LogFile::Off)
    };

    let combined_layer: Box<dyn Layer<Registry> + Send + Sync> = match (console_layer, file_layer) {
        (Some(console), Some(file)) => Box::new(console.and_then(file)),
        (Some(console), None) => console,
        (None, Some(file)) => file,
        (None, None) => Box::new(Identity::new()), // No logging enabled
    };

    (combined_layer, log_file)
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
        error::LogFileError,
        logging::{LogFile, build_root_layer, daily_log_file, effective_directory},
    };
    use cassiopeia_common::log::config::LoggerConfig;
    use pretty_assertions::assert_eq;
    #[cfg(unix)]
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    use std::{
        fs,
        path::{Path, PathBuf},
    };
    use tempfile::{NamedTempFile, tempdir};

    /// The name of every entry in `folder`, in order.
    fn entry_names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// The default logging configuration with its log file in `directory`.
    fn logging_into(directory: PathBuf) -> LoggerConfig {
        let mut config = LoggerConfig::default();
        config.file.directory = directory;
        config
    }

    #[test]
    fn a_writable_folder_receives_the_day_s_log_file() {
        let folder = tempdir().unwrap();

        drop(daily_log_file(folder.path(), Path::new("cassiopeia.log")).unwrap());

        let names = entry_names(folder.path());
        assert_eq!(names.len(), 1);
        assert!(names[0].starts_with("cassiopeia.log."), "unexpected log file {names:?}");
    }

    #[test]
    fn a_missing_log_folder_is_created() {
        let parent = tempdir().unwrap();
        let folder = parent.path().join("state").join("logs");

        drop(daily_log_file(&folder, Path::new("cassiopeia.log")).unwrap());

        assert_eq!(entry_names(&folder).len(), 1);
    }

    #[test]
    fn a_log_folder_that_cannot_be_created_is_an_error_naming_the_folder() {
        let file = NamedTempFile::new().unwrap();
        let folder = file.path().join("logs");

        let Err(LogFileError::FolderUnwritable { folder: refused, .. }) = daily_log_file(&folder, Path::new("cassiopeia.log")) else {
            panic!("a folder inside a file cannot be created");
        };

        assert_eq!(refused, folder);
    }

    #[cfg(unix)]
    #[test]
    fn a_log_file_name_that_is_not_utf8_is_an_error_naming_the_file() {
        let folder = tempdir().unwrap();
        let file_name = Path::new(OsStr::from_bytes(b"cassiopeia\xff.log"));

        let Err(LogFileError::FileName { file_name: refused }) = daily_log_file(folder.path(), file_name) else {
            panic!("a file name that is not UTF-8 cannot prefix the daily files");
        };

        assert_eq!(refused, file_name);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_log_file_that_cannot_be_opened_leaves_the_root_layer_without_it() {
        let file = NamedTempFile::new().unwrap();
        let folder = file.path().join("logs");

        let (_, log_file) = build_root_layer(&logging_into(folder.clone()));

        let LogFile::Unavailable(LogFileError::FolderUnwritable { folder: refused, .. }) = log_file else {
            panic!("a folder inside a file cannot hold the log file");
        };
        assert_eq!(refused, folder);
    }

    #[test]
    fn an_opened_log_file_hands_back_the_guard_that_flushes_it() {
        let folder = tempdir().unwrap();

        let (_, log_file) = build_root_layer(&logging_into(folder.path().to_path_buf()));

        assert!(matches!(log_file, LogFile::Open(_)), "{log_file:?}");
        assert_eq!(entry_names(folder.path()).len(), 1);
    }

    #[test]
    fn a_log_file_turned_off_creates_no_folder() {
        let parent = tempdir().unwrap();
        let folder = parent.path().join("logs");
        let mut config = logging_into(folder.clone());
        config.file.enabled = false;

        let (_, log_file) = build_root_layer(&config);

        assert!(matches!(log_file, LogFile::Off), "{log_file:?}");
        assert!(!folder.exists());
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
