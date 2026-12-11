#[cfg(unix)]
use std::{fs::Permissions, os::unix::fs::PermissionsExt};
use std::{io, path::Path};
use tempfile::{Builder, TempDir};

/// What every private folder's name starts with, so that Cassiopeia's own folders, such as those a
/// killed run leaves behind, can be told apart from others in a shared temporary folder.
const PREFIX: &str = "cassiopeia-";

/// The mode of a private folder on Unix: reading, writing and searching for its owner, and nothing for
/// anyone else.
#[cfg(unix)]
const OWNER_ONLY: u32 = 0o700;

/// Creates a new folder in `parent` that only the user running Cassiopeia can open, named
/// `cassiopeia-` and a random suffix. The folder is removed with everything in it when the returned
/// [`TempDir`] drops, unless it is kept.
///
/// On Unix the folder is created with mode `0700`. Another user can then neither list it nor open
/// anything in it, whatever mode the files in it have, even where `parent` is shared and even after
/// a killed run leaves the folder behind. Elsewhere the folder takes the permissions `parent` passes
/// on to it: Windows gives each user a temporary folder of their own.
///
/// # Errors
///
/// Returns the I/O error when the folder cannot be created, as when `parent` does not exist.
pub fn create_private_folder(parent: &Path) -> io::Result<TempDir> {
    let mut builder = Builder::new();
    builder.prefix(PREFIX);
    #[cfg(unix)]
    builder.permissions(Permissions::from_mode(OWNER_ONLY));
    builder.tempdir_in(parent)
}

#[cfg(test)]
mod tests {
    use crate::private_folder::create_private_folder;
    use pretty_assertions::assert_eq;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use std::{fs, io::ErrorKind};
    use tempfile::TempDir;

    #[test]
    fn a_private_folder_is_created_in_its_parent_under_a_name_that_starts_with_cassiopeia() {
        let parent = TempDir::new().unwrap();

        let folder = create_private_folder(parent.path()).unwrap();

        assert!(folder.path().is_dir());
        assert_eq!(folder.path().parent(), Some(parent.path()));
        let name = folder.path().file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("cassiopeia-"), "{name}");
    }

    #[cfg(unix)]
    #[test]
    fn a_private_folder_opens_to_its_owner_alone() {
        let parent = TempDir::new().unwrap();

        let folder = create_private_folder(parent.path()).unwrap();

        assert_eq!(fs::metadata(folder.path()).unwrap().permissions().mode() & 0o777, 0o700);
    }

    #[test]
    fn a_private_folder_is_removed_with_everything_in_it_once_dropped() {
        let parent = TempDir::new().unwrap();
        let folder = create_private_folder(parent.path()).unwrap();
        fs::write(folder.path().join("input-0.csv"), "id\nS1\n").unwrap();

        drop(folder);

        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
    }

    #[test]
    fn two_private_folders_in_one_parent_never_share_a_path() {
        let parent = TempDir::new().unwrap();

        let first = create_private_folder(parent.path()).unwrap();
        let second = create_private_folder(parent.path()).unwrap();

        assert_ne!(first.path(), second.path());
    }

    #[test]
    fn a_private_folder_in_a_parent_that_does_not_exist_is_an_error() {
        let parent = TempDir::new().unwrap();
        let missing = parent.path().join("missing");

        let Err(error) = create_private_folder(&missing) else {
            panic!("a folder cannot be created in a folder that does not exist");
        };

        assert_eq!(error.kind(), ErrorKind::NotFound);
    }
}
