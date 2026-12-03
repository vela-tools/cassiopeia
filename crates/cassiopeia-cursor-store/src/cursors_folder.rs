use crate::{
    cursor_kind::CursorKind,
    cursor_name::CursorName,
    store_error::StoreError,
    store_file::{STORE_EXTENSION, StoreFile},
};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

/// The stores of `kind` in `folder`, by ascending cursor name, each opened as
/// [`StoreFile::open_existing`] opens it when the iterator reaches it, so a caller that drops each
/// store before the next holds one at a time.
///
/// Every `<cursor>.redb` file in `folder` is a store. A store of another kind of input is left out,
/// and so is a file whose name names no cursor, since no cursor store has such a name. A file whose
/// name names a cursor but that holds no store is refused, as opening it is. A folder that does not
/// exist holds no store, as before the first incremental run.
///
/// # Errors
///
/// Returns [`StoreError::ReadFolder`] when the folder cannot be read. Each store is then opened
/// with the errors of [`StoreFile::open_existing`], but [`StoreError::OtherKind`], so a store a
/// running job holds fails as in use.
pub fn stores_of(folder: &Path, kind: &CursorKind) -> Result<impl Iterator<Item = Result<StoreFile, StoreError>>, StoreError> {
    let kind = *kind;
    Ok(stored_cursors(folder)?
        .into_iter()
        .filter_map(move |cursor| match StoreFile::open_existing(folder, cursor, &kind) {
            Ok(store) => Some(Ok(store)),
            // Another kind of input keeps positions this kind does not read.
            Err(StoreError::OtherKind { .. }) => None,
            Err(
                refusal @ (StoreError::CreateFolder { .. }
                | StoreError::ReadFolder { .. }
                | StoreError::InUse { .. }
                | StoreError::NotFound { .. }
                | StoreError::UnsupportedFormat { .. }
                | StoreError::NotACursorStore { .. }
                | StoreError::Storage { .. }),
            ) => Some(Err(refusal)),
        }))
}

/// The cursors whose stores `folder` holds, of every kind of input.
fn stored_cursors(folder: &Path) -> Result<BTreeSet<CursorName>, StoreError> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(source) => return Err(unreadable(folder, source)),
    };
    entries
        .map(|entry| entry.map(|entry| cursor_of(&entry.path())).map_err(|source| unreadable(folder, source)))
        .filter_map(Result::transpose)
        .collect()
}

/// The cursor whose store the file at `path` is, or `None` when it is none.
fn cursor_of(path: &Path) -> Option<CursorName> {
    if path.extension() != Some(OsStr::new(STORE_EXTENSION)) || !path.is_file() {
        return None;
    }
    path.file_stem()?.to_str()?.parse().ok()
}

/// The refusal of `folder`, which the operating system failed to read with `source`.
fn unreadable(folder: &Path, source: io::Error) -> StoreError {
    StoreError::ReadFolder {
        folder: PathBuf::from(folder),
        source,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        cursor_kind::{CursorKind, StoreFormat},
        cursors_folder::stores_of,
        store_error::StoreError,
        store_file::{OpenedStore, StoreFile},
    };
    use pretty_assertions::assert_eq;
    use redb::{Database, TableDefinition};
    use std::{fs, path::Path};
    use tempfile::TempDir;

    /// The kind the tests list, which no input is.
    const OTHER: CursorKind = CursorKind::new("other", StoreFormat::new(1), "an input of the other kind");

    /// A second kind, recorded as a SensorThings store records its kind.
    const SENSORTHINGS: CursorKind = CursorKind::new("sensorthings", StoreFormat::new(1), "a SensorThings input");

    /// Opens the store `name` of `folder` as `kind`, creating it when there is none.
    fn open(folder: &Path, name: &str, kind: &CursorKind) -> StoreFile {
        match StoreFile::open(folder, name.parse().unwrap(), kind, |_| Ok(())).unwrap() {
            OpenedStore::Created(file) | OpenedStore::Found(file) => file,
        }
    }

    /// The names of the stores of [`OTHER`] `folder` lists, or the message the first refused store
    /// failed with.
    fn listed(folder: &Path) -> Result<Vec<String>, String> {
        stores_of(folder, &OTHER)
            .map_err(|refusal| refusal.to_string())?
            .map(|store| store.map(|store| store.cursor().to_string()).map_err(|refusal| refusal.to_string()))
            .collect()
    }

    #[test]
    fn listing_a_kind_skips_stores_of_other_kinds() {
        let folder = TempDir::new().unwrap();
        drop(open(folder.path(), "a", &SENSORTHINGS));
        drop(open(folder.path(), "b", &OTHER));
        fs::write(folder.path().join("notes.txt"), "").unwrap();

        assert_eq!(listed(folder.path()), Ok(vec!["b".to_owned()]));
    }

    #[test]
    fn stores_are_listed_by_name() {
        let folder = TempDir::new().unwrap();
        for name in ["c", "a", "b"] {
            drop(open(folder.path(), name, &OTHER));
        }

        assert_eq!(listed(folder.path()), Ok(vec!["a".to_owned(), "b".to_owned(), "c".to_owned()]));
    }

    #[test]
    fn listing_fails_while_a_store_is_held() {
        let folder = TempDir::new().unwrap();
        drop(open(folder.path(), "a", &OTHER));
        let held = open(folder.path(), "b", &OTHER);

        assert_eq!(listed(folder.path()), Err("cursor 'b' is in use by a running job".to_owned()));
        drop(held);
    }

    #[test]
    fn a_file_that_names_no_cursor_is_left_out() {
        let folder = TempDir::new().unwrap();
        drop(open(folder.path(), "a", &OTHER));
        fs::write(folder.path().join("Notes.redb"), "").unwrap();
        fs::write(folder.path().join("b.txt"), "").unwrap();
        fs::create_dir(folder.path().join("c.redb")).unwrap();

        assert_eq!(listed(folder.path()), Ok(vec!["a".to_owned()]));
    }

    #[test]
    fn a_file_named_as_a_cursor_that_holds_no_store_is_refused_as_opening_it_is() {
        let foreign = TempDir::new().unwrap();
        let database = Database::create(foreign.path().join("a.redb")).unwrap();
        let transaction = database.begin_write().unwrap();
        transaction
            .open_table(TableDefinition::<&str, u64>::new("readings"))
            .unwrap()
            .insert("pm10", 1)
            .unwrap();
        transaction.commit().unwrap();
        drop(database);
        let blank = TempDir::new().unwrap();
        drop(Database::create(blank.path().join("a.redb")).unwrap());

        for folder in [foreign.path(), blank.path()] {
            assert_eq!(
                listed(folder),
                Err(format!("cursor 'a' cannot be opened: '{}' is no cursor store", folder.join("a.redb").display()))
            );
        }
    }

    #[test]
    fn a_folder_that_does_not_exist_holds_no_store() {
        let folder = TempDir::new().unwrap();

        assert_eq!(listed(&folder.path().join("cursors")), Ok(Vec::new()));
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_named() {
        let folder = TempDir::new().unwrap();
        let file = folder.path().join("cursors");
        fs::write(&file, "").unwrap();

        let refusal = stores_of(&file, &OTHER).err().unwrap();

        assert!(matches!(refusal, StoreError::ReadFolder { .. }), "{refusal:?}");
        assert_eq!(refusal.to_string(), format!("the cursors folder '{}' cannot be read", file.display()));
    }
}
