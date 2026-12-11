//! An exclusive hold on the feedback notice state, from a read to the write that follows it.

use crate::{
    error::StateFileError,
    state::NoticeState,
    state_file::{StoredState, load, save},
};
use std::{
    fs::{File, OpenOptions, create_dir_all},
    path::{Path, PathBuf},
};

/// The extension of the lock file kept beside the state file, in place of the state file's own.
const LOCK_EXTENSION: &str = "lock";

/// The state file at a path, held exclusively until this is dropped.
///
/// A run that counts itself and `cassiopeia feedback off` each read the state, change it, and write
/// it back. Holding the lock from the read to the write keeps one from writing over the other's
/// change, such as a run turning notices back on that were just turned off. Every write goes through
/// a held file, so no write can skip the lock.
///
/// The lock is taken on a lock file beside the state file: saving replaces the state file with a new
/// one, so a lock on the state file itself would hold the old file and keep nothing out.
#[derive(Debug)]
pub struct LockedStateFile<'path> {
    /// The state file.
    path: &'path Path,
    /// The open lock file, kept only to be closed when this is dropped, which releases the lock.
    _lock: File,
}

impl<'path> LockedStateFile<'path> {
    /// Takes the lock on the state file at `path`, waiting while another command holds it.
    ///
    /// The state file's folder and the lock file are created when they do not exist yet. The lock
    /// file stays once released: removing it would let a command that opened it before the removal
    /// lock a file no other command can find.
    ///
    /// # Errors
    ///
    /// [`StateFileError::NoFolder`] when `path` has no parent folder, [`StateFileError::Write`] when
    /// the folder cannot be created, and [`StateFileError::Lock`] when the lock file cannot be opened
    /// or locked.
    pub fn open(path: &'path Path) -> Result<LockedStateFile<'path>, StateFileError> {
        let folder = path.parent().ok_or_else(|| StateFileError::NoFolder { path: path.to_path_buf() })?;
        create_dir_all(folder).map_err(|source| StateFileError::Write {
            source,
            path: path.to_path_buf(),
        })?;

        let lock_file = lock_path(path);
        let lock = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&lock_file)
            .and_then(|lock| lock.lock().map(|()| lock))
            .map_err(|source| StateFileError::Lock { source, path: lock_file })?;
        Ok(LockedStateFile { path, _lock: lock })
    }

    /// Loads the state the held file keeps, as [`load`] does.
    ///
    /// # Errors
    ///
    /// [`StateFileError::Read`] when the file exists but cannot be read.
    pub fn load(&self) -> Result<StoredState, StateFileError> {
        load(self.path)
    }

    /// Saves `state` to the held file, replacing it whole, as [`save`] does.
    ///
    /// # Errors
    ///
    /// [`StateFileError::Serialize`] when the state cannot be turned into JSON, and
    /// [`StateFileError::Write`] when the temporary file or the rename fails.
    pub fn save(&self, state: &NoticeState) -> Result<(), StateFileError> {
        save(self.path, state)
    }
}

/// The lock file kept beside the state file at `path`: its name with the `lock` extension.
#[must_use]
pub(crate) fn lock_path(path: &Path) -> PathBuf {
    path.with_extension(LOCK_EXTENSION)
}

#[cfg(test)]
mod tests {
    use crate::{
        error::StateFileError,
        locked_state_file::{LockedStateFile, lock_path},
        preference::Preference,
        state::NoticeState,
        state_file::StoredState,
    };
    use pretty_assertions::assert_eq;
    use std::{
        fs::{OpenOptions, TryLockError, create_dir},
        path::{Path, PathBuf},
    };
    use tempfile::tempdir;

    /// Whether another handle could take the lock on `lock_file` now, released at once if it could.
    fn lock_is_free(lock_file: &Path) -> bool {
        let other = OpenOptions::new().write(true).open(lock_file).expect("the lock file opens");
        match other.try_lock() {
            Ok(()) => true,
            Err(TryLockError::WouldBlock) => false,
            Err(TryLockError::Error(error)) => panic!("the lock could not be tried: {error}"),
        }
    }

    #[test]
    fn the_lock_file_sits_beside_the_state_file_with_the_lock_extension() {
        assert_eq!(
            lock_path(Path::new("state/feedback-notices.json")),
            PathBuf::from("state/feedback-notices.lock")
        );
    }

    #[test]
    fn opening_creates_the_folder_and_the_lock_file_but_no_state_file() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("state").join("feedback-notices.json");

        let _held = LockedStateFile::open(&path).expect("the state file locks");

        assert!(lock_path(&path).is_file());
        assert!(!path.exists());
    }

    #[test]
    fn a_held_state_file_keeps_every_other_lock_out_until_it_is_dropped() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");

        let held = LockedStateFile::open(&path).expect("the state file locks");
        assert!(!lock_is_free(&lock_path(&path)));

        drop(held);
        assert!(lock_is_free(&lock_path(&path)));
    }

    #[test]
    fn a_held_state_file_saves_and_loads_back() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        let state = NoticeState::new(Preference::Disabled, 4, None, 1);

        let held = LockedStateFile::open(&path).expect("the state file locks");
        held.save(&state).expect("the state saves");

        let Ok(StoredState::Readable(loaded)) = held.load() else {
            panic!("expected a readable state");
        };
        assert_eq!(loaded, state);
    }

    #[test]
    fn a_path_without_a_folder_cannot_be_locked() {
        assert!(matches!(LockedStateFile::open(Path::new("/")), Err(StateFileError::NoFolder { .. })));
    }

    #[test]
    fn a_folder_in_place_of_the_lock_file_is_a_lock_error_naming_it() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        create_dir(lock_path(&path)).expect("the folder is created");

        let Err(StateFileError::Lock { path: named, .. }) = LockedStateFile::open(&path) else {
            panic!("expected a lock error");
        };
        assert_eq!(named, lock_path(&path));
    }
}
