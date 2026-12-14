//! Loading the feedback notice state from its file, and saving it back atomically.

use crate::{error::StateFileError, state::NoticeState};
use std::{
    fs::{create_dir_all, read},
    io::{ErrorKind, Write},
    path::Path,
};
use tempfile::NamedTempFile;

/// What the state file holds.
#[derive(Debug)]
pub enum StoredState {
    /// A feedback notice state: the one the file holds, or a fresh one when no file exists yet.
    Readable(NoticeState),
    /// Contents that are no feedback notice state, such as a file edited by hand or saved in an
    /// encoding other than UTF-8, as Notepad's UTF-16. No notice appears while the file is damaged, and only `cassiopeia feedback on` or `cassiopeia feedback off` replaces
    /// it, so a damaged file silences notices instead of resetting their schedule.
    Damaged(serde_json::Error),
}

/// Loads the state kept at `path`: a fresh state when no file exists yet, and
/// [`StoredState::Damaged`] when the file holds no feedback notice state.
///
/// Reading needs no lock: a save replaces the file whole, so a reader sees the old state or the
/// new one.
///
/// # Errors
///
/// [`StateFileError::Read`] when the file exists but cannot be read.
pub fn load(path: &Path) -> Result<StoredState, StateFileError> {
    // Read as bytes, so contents that are no UTF-8 are a damaged state, as any other that is no JSON,
    // rather than a file that cannot be read.
    match read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).map_or_else(StoredState::Damaged, StoredState::Readable)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(StoredState::Readable(NoticeState::default())),
        Err(source) => Err(StateFileError::Read {
            source,
            path: path.to_path_buf(),
        }),
    }
}

/// Saves `state` to `path`, creating its folder when needed.
///
/// The state is written to a temporary file in the same folder and renamed over `path`, so a reader
/// sees the old state or the new one, never a partly written file. Only a
/// [`LockedStateFile`](crate::locked_state_file::LockedStateFile) saves, so two commands never write
/// over each other's change.
///
/// # Errors
///
/// [`StateFileError::NoFolder`] when `path` has no parent folder, [`StateFileError::Serialize`] when
/// the state cannot be turned into JSON, and [`StateFileError::Write`] when the folder, the
/// temporary file, or the rename fails.
pub(crate) fn save(path: &Path, state: &NoticeState) -> Result<(), StateFileError> {
    let write_error = |source| StateFileError::Write {
        source,
        path: path.to_path_buf(),
    };
    let folder = path.parent().ok_or_else(|| StateFileError::NoFolder { path: path.to_path_buf() })?;
    let json = serde_json::to_vec_pretty(state).map_err(StateFileError::Serialize)?;

    create_dir_all(folder).map_err(write_error)?;
    let mut staged = NamedTempFile::new_in(folder).map_err(write_error)?;
    staged.write_all(&json).map_err(write_error)?;
    staged.persist(path).map_err(|error| write_error(error.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{
        error::StateFileError,
        notice_count::NoticeCount,
        preference::Preference,
        run_count::RunCount,
        state::NoticeState,
        state_file::{StoredState, load, save},
    };
    use pretty_assertions::assert_eq;
    use std::{
        fs::{read, read_dir, write},
        path::Path,
    };
    use tempfile::tempdir;

    fn sample_state() -> NoticeState {
        let last_shown = "2026-11-16T09:00:00Z".parse().expect("the test instant must be an RFC 3339 time");
        NoticeState::new(Preference::Disabled, RunCount::new(5), Some(last_shown), NoticeCount::new(3))
    }

    /// The state `path` holds, failing the test when it is damaged or cannot be read.
    fn readable(path: &Path) -> NoticeState {
        let Ok(StoredState::Readable(state)) = load(path) else {
            panic!("expected a readable state at {}", path.display());
        };
        state
    }

    #[test]
    fn a_missing_file_loads_as_a_fresh_state() {
        let folder = tempdir().expect("a temporary folder");

        assert_eq!(readable(&folder.path().join("feedback-notices.json")), NoticeState::default());
    }

    #[test]
    fn a_saved_state_loads_back_unchanged() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");

        save(&path, &sample_state()).expect("the state saves");

        assert_eq!(readable(&path), sample_state());
    }

    #[test]
    fn saving_creates_a_folder_that_does_not_exist_yet() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("state").join("cassiopeia").join("feedback-notices.json");

        save(&path, &sample_state()).expect("the state saves");

        assert!(path.is_file());
    }

    #[test]
    fn saving_leaves_no_temporary_file_behind() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");

        save(&path, &sample_state()).expect("the state saves");

        let names: Vec<_> = read_dir(folder.path())
            .expect("the folder lists")
            .map(|entry| entry.expect("an entry").file_name())
            .collect();
        assert_eq!(names, vec!["feedback-notices.json"]);
    }

    #[test]
    fn a_file_that_is_no_json_loads_as_damaged_and_is_left_untouched() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        write(&path, "{ not json").expect("the damaged file is written");

        assert!(matches!(load(&path), Ok(StoredState::Damaged(_))));
        assert_eq!(read(&path).expect("the file reads"), b"{ not json");
    }

    #[test]
    fn a_file_saved_as_utf_16_loads_as_damaged_and_is_left_untouched() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        let utf_16: Vec<u8> = "\u{feff}{\"preference\":\"enabled\",\"runs_completed\":0,\"last_shown\":null,\"notices_shown\":0}"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        write(&path, &utf_16).expect("the file is written");

        assert!(matches!(load(&path), Ok(StoredState::Damaged(_))));
        assert_eq!(read(&path).expect("the file reads"), utf_16);
    }

    #[test]
    fn a_file_whose_text_is_no_utf_8_loads_as_damaged() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        write(&path, b"{\"preference\":\"\xffnabled\"}").expect("the file is written");

        assert!(matches!(load(&path), Ok(StoredState::Damaged(_))));
    }

    #[test]
    fn a_file_of_another_shape_loads_as_damaged() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        write(&path, r#"{"preference":"maybe","runs_completed":0,"last_shown":null,"notices_shown":0}"#).expect("the file is written");

        let Ok(StoredState::Damaged(reason)) = load(&path) else {
            panic!("expected a damaged state");
        };
        assert!(reason.to_string().contains("maybe"), "{reason}");
    }

    #[test]
    fn a_folder_in_place_of_the_file_is_a_read_error() {
        let folder = tempdir().expect("a temporary folder");

        assert!(matches!(load(folder.path()), Err(StateFileError::Read { .. })));
    }

    #[test]
    fn saving_over_an_existing_file_replaces_it_with_a_whole_state() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        save(&path, &NoticeState::default()).expect("the first state saves");

        save(&path, &sample_state()).expect("the second state saves");

        assert_eq!(readable(&path), sample_state());
    }

    #[test]
    fn saving_over_a_damaged_file_replaces_it() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        write(&path, "{ not json").expect("the damaged file is written");

        save(&path, &sample_state()).expect("the state saves");

        assert_eq!(readable(&path), sample_state());
    }

    #[test]
    fn a_path_without_a_folder_cannot_be_saved_to() {
        assert!(matches!(save(Path::new("/"), &sample_state()), Err(StateFileError::NoFolder { .. })));
    }
}
