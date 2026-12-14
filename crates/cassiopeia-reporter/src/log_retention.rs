//! Keeping the log folder to the newest daily log files.
//!
//! The rotating appender's own `max_log_files` is not used: it prints a line to stderr for every old
//! file it cannot delete, on every command, and it deletes any file whose name merely starts with
//! the log file's name. Retention here deletes only the daily files the rotation names, by the date
//! in their names, and leaves a file it cannot delete without a word.

use std::{
    cmp::Reverse,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use time::{Date, OffsetDateTime, macros::format_description};
use tracing_appender::rolling::RollingFileAppender;

/// How many daily log files the log folder keeps: about a week of logs.
const KEPT_LOG_FILES: usize = 7;

/// The date of a daily log file called `name`, if the daily rotation of `file_name` named it, as
/// `cassiopeia.log.2026-12-11`; `None` for any other name.
fn daily_file_date(name: &str, file_name: &str) -> Option<Date> {
    let date = name.strip_prefix(file_name)?.strip_prefix('.')?;
    Date::parse(date, format_description!("[year]-[month]-[day]")).ok()
}

/// Deletes the daily log files of `file_name` in `folder` past the [`KEPT_LOG_FILES`] newest, by the
/// date in their names, and returns how many it deleted.
///
/// A file that cannot be deleted stays where it is and is not reported. It is one another user
/// wrote into a shared folder, which this user cannot change, and the folder still stops growing:
/// the daily files this user writes are the ones deleted as they age. A folder that cannot be read,
/// or a `file_name` that is not UTF-8, deletes nothing.
fn prune_daily_files(folder: &Path, file_name: &Path) -> usize {
    let (Some(file_name), Ok(entries)) = (file_name.to_str(), fs::read_dir(folder)) else {
        return 0;
    };
    let mut daily: Vec<(Date, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| Some((daily_file_date(entry.file_name().to_str()?, file_name)?, entry.path())))
        .collect();
    daily.sort_unstable_by_key(|(date, _)| Reverse(*date));
    let daily = daily;

    // `remove_file` never deletes a directory, so a directory named like a daily file is skipped
    // with the rest that cannot be deleted.
    daily.into_iter().skip(KEPT_LOG_FILES).filter(|(_, path)| fs::remove_file(path).is_ok()).count()
}

/// The UTC day it is now, the clock the rotating appender dates its files by.
fn today() -> Date {
    OffsetDateTime::now_utc().date()
}

/// The daily log file, which deletes the oldest daily files past [`KEPT_LOG_FILES`] as it opens and
/// again each time it moves on to a new day, so a run that lasts for weeks keeps the folder as short
/// as a single command does.
pub(crate) struct RetainedLogFile {
    /// The appender that writes and rotates the daily files.
    appender: RollingFileAppender,
    /// The folder the daily files are written into.
    folder: PathBuf,
    /// The configured log file name the daily files are named after.
    file_name: PathBuf,
    /// The day of the last write.
    day: Date,
}

impl RetainedLogFile {
    /// Wraps `appender`, which writes the daily files of `file_name` into `folder`, and deletes the
    /// oldest of them past [`KEPT_LOG_FILES`].
    ///
    /// The appender has already created today's file, so it counts among the files kept.
    pub(crate) fn new(appender: RollingFileAppender, folder: PathBuf, file_name: PathBuf) -> RetainedLogFile {
        prune_daily_files(&folder, &file_name);
        RetainedLogFile {
            appender,
            folder,
            file_name,
            day: today(),
        }
    }
}

impl Write for RetainedLogFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // The appender moves on to the new day's file as it writes, so the files are counted after
        // the write, with the new day's file among them.
        let written = self.appender.write(buf)?;
        let now = today();
        if now != self.day {
            self.day = now;
            prune_daily_files(&self.folder, &self.file_name);
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.appender.flush()
    }
}

#[cfg(test)]
mod tests {
    use crate::log_retention::{KEPT_LOG_FILES, RetainedLogFile, daily_file_date, prune_daily_files, today};
    use pretty_assertions::assert_eq;
    use std::{
        fs,
        io::Write,
        path::{Path, PathBuf},
    };
    use tempfile::tempdir;
    use time::{Duration, macros::date};
    use tracing_appender::rolling::{RollingFileAppender, Rotation};

    /// The name of every entry in `folder`, in order.
    fn entry_names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Writes an old daily log file of `cassiopeia.log` for January `day` of 2000 into `folder`.
    fn write_old_daily_file(folder: &Path, day: u8) {
        fs::write(folder.join(format!("cassiopeia.log.2000-01-{day:02}")), "{}\n").unwrap();
    }

    /// A daily log file of `cassiopeia.log` in `folder`, opened as a run opens it.
    fn open_log_file(folder: &Path) -> RetainedLogFile {
        let appender = RollingFileAppender::builder()
            .rotation(Rotation::DAILY)
            .filename_prefix("cassiopeia.log")
            .build(folder)
            .unwrap();
        RetainedLogFile::new(appender, folder.to_path_buf(), PathBuf::from("cassiopeia.log"))
    }

    #[test]
    fn a_daily_file_name_gives_its_date() {
        assert_eq!(daily_file_date("cassiopeia.log.2026-12-11", "cassiopeia.log"), Some(date!(2026 - 12 - 11)));
    }

    #[test]
    fn a_name_the_daily_rotation_does_not_give_has_no_date() {
        for name in [
            "cassiopeia.log",
            "cassiopeia.log.bak",
            "cassiopeia.log.2026-02-30",
            "cassiopeia.log2026-12-11",
            "cassiopeia.log.2026-12-11.gz",
            "other.log.2026-12-11",
        ] {
            assert_eq!(daily_file_date(name, "cassiopeia.log"), None, "{name}");
        }
    }

    #[test]
    fn only_the_newest_daily_files_by_the_date_in_their_names_are_kept() {
        let folder = tempdir().unwrap();
        for day in [5, 1, 9, 3, 7, 2, 8, 4, 6] {
            write_old_daily_file(folder.path(), day);
        }

        let deleted = prune_daily_files(folder.path(), Path::new("cassiopeia.log"));

        assert_eq!(deleted, 2);
        let expected: Vec<String> = (3..=9).map(|day| format!("cassiopeia.log.2000-01-{day:02}")).collect();
        assert_eq!(entry_names(folder.path()), expected);
    }

    #[test]
    fn files_that_only_share_the_log_file_name_are_never_deleted() {
        let folder = tempdir().unwrap();
        for day in 1..=9 {
            write_old_daily_file(folder.path(), day);
        }
        let others = [
            "cassiopeia.log",
            "cassiopeia.log.bak",
            "cassiopeia.log.2000-02-30",
            "notes.txt",
            "other.log.2000-01-01",
        ];
        for name in others {
            fs::write(folder.path().join(name), "kept").unwrap();
        }

        prune_daily_files(folder.path(), Path::new("cassiopeia.log"));

        let names = entry_names(folder.path());
        for name in others {
            assert!(names.iter().any(|kept| kept == name), "{name} was deleted: {names:?}");
        }
        assert_eq!(names.len(), others.len() + KEPT_LOG_FILES, "{names:?}");
    }

    #[test]
    fn a_daily_file_that_cannot_be_deleted_is_skipped_and_the_rest_are_still_deleted() {
        let folder = tempdir().unwrap();
        // A directory cannot be removed as a file, whichever user runs the test, as a file another
        // user owns in a shared folder cannot.
        fs::create_dir(folder.path().join("cassiopeia.log.2000-01-01")).unwrap();
        for day in 2..=9 {
            write_old_daily_file(folder.path(), day);
        }

        let deleted = prune_daily_files(folder.path(), Path::new("cassiopeia.log"));

        assert_eq!(deleted, 1);
        let names = entry_names(folder.path());
        assert!(names.iter().any(|name| name == "cassiopeia.log.2000-01-01"), "{names:?}");
        assert!(!names.iter().any(|name| name == "cassiopeia.log.2000-01-02"), "{names:?}");
    }

    #[test]
    fn a_folder_that_cannot_be_read_deletes_nothing() {
        let folder = tempdir().unwrap();

        assert_eq!(prune_daily_files(&folder.path().join("missing"), Path::new("cassiopeia.log")), 0);
    }

    #[test]
    fn opening_the_log_file_keeps_today_s_file_among_the_newest() {
        let folder = tempdir().unwrap();
        for day in 1..=9 {
            write_old_daily_file(folder.path(), day);
        }

        drop(open_log_file(folder.path()));

        let names = entry_names(folder.path());
        assert_eq!(names.len(), KEPT_LOG_FILES, "{names:?}");
        assert!(
            names.iter().any(|name| !name.starts_with("cassiopeia.log.2000-")),
            "today's file is gone: {names:?}"
        );
    }

    #[test]
    fn writing_on_a_new_day_deletes_the_oldest_daily_files() {
        let folder = tempdir().unwrap();
        let mut log_file = open_log_file(folder.path());
        for day in 1..=9 {
            write_old_daily_file(folder.path(), day);
        }
        log_file.day = today() - Duration::days(1);

        log_file.write_all(b"{}\n").unwrap();

        assert_eq!(entry_names(folder.path()).len(), KEPT_LOG_FILES);
        assert_eq!(log_file.day, today());
    }

    #[test]
    fn writing_on_the_same_day_deletes_nothing() {
        let folder = tempdir().unwrap();
        let mut log_file = open_log_file(folder.path());
        for day in 1..=9 {
            write_old_daily_file(folder.path(), day);
        }

        log_file.write_all(b"{}\n").unwrap();

        assert_eq!(entry_names(folder.path()).len(), 10);
    }
}
