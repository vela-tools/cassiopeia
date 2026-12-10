//! Loading the feedback notice state from its file, and saving it back atomically.

use crate::{error::StateFileError, state::NoticeState};
use std::{
    fs::{create_dir_all, read_to_string},
    io::{ErrorKind, Write},
    path::Path,
};
use tempfile::NamedTempFile;

/// Loads the state kept at `path`, or a fresh state when no file exists yet.
///
/// # Errors
///
/// [`StateFileError::Read`] when the file exists but cannot be read, and [`StateFileError::Parse`]
/// when it is not a feedback notice state. The file is never touched, so an unreadable state
/// silences notices rather than resetting their schedule.
pub fn load(path: &Path) -> Result<NoticeState, StateFileError> {
    match read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|source| StateFileError::Parse {
            source,
            path: path.to_path_buf(),
        }),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(NoticeState::default()),
        Err(source) => Err(StateFileError::Read {
            source,
            path: path.to_path_buf(),
        }),
    }
}

/// Saves `state` to `path`, creating its folder when needed.
///
/// The state is written to a temporary file in the same folder and renamed over `path`, so a reader
/// sees the old state or the new one, never a partly written file.
///
/// # Errors
///
/// [`StateFileError::NoFolder`] when `path` has no parent folder, [`StateFileError::Serialize`] when
/// the state cannot be turned into JSON, and [`StateFileError::Write`] when the folder, the
/// temporary file, or the rename fails.
pub fn save(path: &Path, state: &NoticeState) -> Result<(), StateFileError> {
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
        preference::Preference,
        state::NoticeState,
        state_file::{load, save},
    };
    use pretty_assertions::assert_eq;
    use std::{
        fs::{read, read_dir, write},
        path::Path,
    };
    use tempfile::tempdir;

    fn sample_state() -> NoticeState {
        let last_shown = "2026-11-16T09:00:00Z".parse().expect("the test instant must be an RFC 3339 time");
        NoticeState::new(Preference::Disabled, 5, Some(last_shown), 3)
    }

    #[test]
    fn a_missing_file_loads_as_a_fresh_state() {
        let folder = tempdir().expect("a temporary folder");

        assert_eq!(
            load(&folder.path().join("feedback-notices.json")).expect("a missing file is no error"),
            NoticeState::default()
        );
    }

    #[test]
    fn a_saved_state_loads_back_unchanged() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");

        save(&path, &sample_state()).expect("the state saves");

        assert_eq!(load(&path).expect("the state loads"), sample_state());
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
    fn an_invalid_file_is_a_parse_error_and_is_left_untouched() {
        let folder = tempdir().expect("a temporary folder");
        let path = folder.path().join("feedback-notices.json");
        write(&path, "{ not json").expect("the corrupt file is written");

        assert!(matches!(load(&path), Err(StateFileError::Parse { .. })));
        assert_eq!(read(&path).expect("the file reads"), b"{ not json");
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

        assert_eq!(load(&path).expect("the state loads"), sample_state());
    }

    #[test]
    fn a_path_without_a_folder_cannot_be_saved_to() {
        assert!(matches!(save(Path::new("/"), &sample_state()), Err(StateFileError::NoFolder { .. })));
    }
}
