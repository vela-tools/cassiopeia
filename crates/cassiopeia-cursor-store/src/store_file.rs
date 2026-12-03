use crate::{
    cursor_kind::CursorKind,
    cursor_name::CursorName,
    store_error::StoreError,
    store_metadata::{Found, found, record_kind, recorded},
};
use redb::{Database, DatabaseError, ReadTransaction, ReadableDatabase, StorageError, WriteTransaction};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

/// The extension of a store's file.
pub(crate) const STORE_EXTENSION: &str = "redb";

/// The file of one cursor store, `<folder>/<cursor>.redb`, a redb database held open.
///
/// An open store holds its file exclusively, against every other open in this process and in any
/// other, until it is dropped, so two runs never advance one cursor. A change is durable once it
/// returns, which redb's default durability gives.
#[derive(Debug)]
pub struct StoreFile {
    /// The database.
    database: Database,
    /// The cursor the store keeps.
    cursor: CursorName,
    /// The store's file.
    path: PathBuf,
}

/// A store as an open of [`StoreFile::open`] leaves it.
#[derive(Debug)]
pub enum OpenedStore {
    /// The open created the store, which records its kind, its format and what its creation wrote.
    Created(StoreFile),
    /// The store was there, of the kind and format it was opened as.
    Found(StoreFile),
}

impl StoreFile {
    /// Opens the store of the cursor `cursor` in `folder` as a store of `kind`, creating the folder
    /// and the store when there is none.
    ///
    /// A new store records `kind` and its format, and `create` writes what else the kind records and
    /// the tables it holds, all in the one write transaction that creates the store. A database file
    /// that holds no table is such a new store.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InUse`] while another handle holds the store, [`StoreError::OtherKind`]
    /// or [`StoreError::UnsupportedFormat`] for a store of another kind of input or another format,
    /// [`StoreError::NotACursorStore`] for a file that is no cursor store,
    /// [`StoreError::CreateFolder`] when the folder cannot be created, and [`StoreError::Storage`]
    /// when the database fails, `create` included.
    pub fn open(
        folder: &Path,
        cursor: CursorName,
        kind: &CursorKind,
        create: impl FnOnce(&WriteTransaction) -> Result<(), redb::Error>,
    ) -> Result<OpenedStore, StoreError> {
        fs::create_dir_all(folder).map_err(|source| StoreError::CreateFolder {
            folder: folder.to_owned(),
            source,
        })?;
        let path = store_path(folder, &cursor);
        let database = Database::create(&path).map_err(|error| refusal(error, &cursor))?;
        let file = StoreFile { database, cursor, path };
        match file.found(kind)? {
            Found::Store => Ok(OpenedStore::Found(file)),
            Found::Nothing => {
                file.rewrite(|transaction| {
                    record_kind(transaction, kind)
                        .and_then(|()| create(transaction))
                        .map_err(StoreError::storage(&file.cursor))
                })?;
                Ok(OpenedStore::Created(file))
            }
        }
    }

    /// Opens the store of the cursor `cursor` in `folder`, which must already exist, as a store of
    /// `kind`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] when `folder` holds no store for `cursor`,
    /// [`StoreError::NotACursorStore`] for a file that holds no table, and the errors of
    /// [`StoreFile::open`] but [`StoreError::CreateFolder`].
    pub fn open_existing(folder: &Path, cursor: CursorName, kind: &CursorKind) -> Result<StoreFile, StoreError> {
        let path = store_path(folder, &cursor);
        let database = match Database::open(&path) {
            Ok(database) => database,
            Err(DatabaseError::Storage(StorageError::Io(error))) if error.kind() == ErrorKind::NotFound => {
                return Err(StoreError::NotFound {
                    cursor,
                    folder: folder.to_owned(),
                });
            }
            Err(other) => return Err(refusal(other, &cursor)),
        };
        let file = StoreFile { database, cursor, path };
        match file.found(kind)? {
            Found::Store => Ok(file),
            Found::Nothing => {
                let StoreFile { cursor, path, .. } = file;
                Err(StoreError::NotACursorStore { cursor, path })
            }
        }
    }

    /// The cursor the store keeps.
    #[must_use]
    pub const fn cursor(&self) -> &CursorName {
        &self.cursor
    }

    /// The store's file, `<folder>/<cursor>.redb`.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The text the store records under `key`, a key of its kind, or `None` when it records nothing
    /// under it.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Storage`] when the database fails.
    pub fn recorded(&self, key: impl Into<&'static str>) -> Result<Option<Box<str>>, StoreError> {
        recorded(&self.read()?, key).map_err(StoreError::storage(&self.cursor))
    }

    /// A read transaction of the store, which sees the store as its last committed change left it.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Storage`] when the database fails.
    pub fn read(&self) -> Result<ReadTransaction, StoreError> {
        self.database.begin_read().map_err(StoreError::storage(&self.cursor))
    }

    /// Changes the store as `change` writes it, in one write transaction, which is dropped, and so
    /// changes nothing, when `change` fails.
    ///
    /// # Errors
    ///
    /// Returns what `change` fails with, and [`StoreError::Storage`] when the database fails.
    pub fn rewrite<E: From<StoreError>>(&self, change: impl FnOnce(&WriteTransaction) -> Result<(), E>) -> Result<(), E> {
        let transaction = self.database.begin_write().map_err(StoreError::storage(&self.cursor))?;
        change(&transaction)?;
        transaction.commit().map_err(StoreError::storage(&self.cursor))?;
        Ok(())
    }

    /// What the store holds, opened as a store of `kind`.
    fn found(&self, kind: &CursorKind) -> Result<Found, StoreError> {
        found(&self.read()?, kind, &self.cursor, &self.path)
    }
}

/// The file of the cursor `cursor` in `folder`.
fn store_path(folder: &Path, cursor: &CursorName) -> PathBuf {
    folder.join(cursor.as_str()).with_extension(STORE_EXTENSION)
}

/// What an open of the store of `cursor` that `error` stopped is refused as: in use while another
/// handle holds the file.
fn refusal(error: DatabaseError, cursor: &CursorName) -> StoreError {
    // A handle of another redb version holds the file under a locking protocol of its own. The
    // error enum is non-exhaustive, so every other failure, a later one included, is a database
    // failure.
    if matches!(error, DatabaseError::DatabaseAlreadyOpen | DatabaseError::LockProtocolMismatch) {
        return StoreError::InUse {
            // Each error owns the name of the cursor it names, and outlives the store.
            cursor: cursor.clone(),
        };
    }
    StoreError::storage(cursor)(error)
}

#[cfg(test)]
mod tests {
    use crate::{
        cursor_kind::{CursorKind, StoreFormat},
        cursor_name::CursorName,
        store_error::StoreError,
        store_file::{OpenedStore, StoreFile},
        store_metadata::{METADATA, record},
    };
    use pretty_assertions::assert_eq;
    use redb::{Database, ReadableDatabase, ReadableTable, StorageError, TableDefinition, WriteTransaction};
    use std::{fs, path::Path};
    use strum::IntoStaticStr;

    /// The kind every test opens its stores as, which no input is.
    const OTHER: CursorKind = CursorKind::new("other", StoreFormat::new(1), "an input of the other kind");

    /// A second kind, recorded as a SensorThings store records its kind.
    const SENSORTHINGS: CursorKind = CursorKind::new("sensorthings", StoreFormat::new(1), "a SensorThings input");

    /// What a store of [`OTHER`] records about itself beside its kind and format.
    #[derive(Debug, Clone, Copy, IntoStaticStr)]
    #[strum(serialize_all = "kebab-case")]
    enum OtherKey {
        /// The station the store's readings were read from.
        Station,
        /// The district of the station.
        District,
    }

    /// A table of the tests' own, which a store of [`OTHER`] holds beside its metadata.
    const READINGS: TableDefinition<&str, u64> = TableDefinition::new("readings");

    fn cursor(name: &str) -> CursorName {
        CursorName::try_from(name.to_owned()).unwrap()
    }

    /// Opens the store `name` of `folder` as `kind`, creating it with nothing but its kind and format.
    fn open(folder: &Path, name: &str, kind: &CursorKind) -> Result<StoreFile, StoreError> {
        StoreFile::open(folder, cursor(name), kind, |_| Ok(())).map(|opened| match opened {
            OpenedStore::Created(file) | OpenedStore::Found(file) => file,
        })
    }

    /// The message `outcome` failed with.
    fn refusal<T>(outcome: Result<T, StoreError>) -> String {
        outcome.err().map(|error| error.to_string()).unwrap_or_default()
    }

    /// The text the store at `path` records under `key`.
    fn metadata(path: &Path, key: &str) -> Option<String> {
        let database = Database::open(path).unwrap();
        let transaction = database.begin_read().unwrap();
        let table = transaction.open_table(METADATA).unwrap();
        table.get(key).unwrap().map(|value| value.value().to_owned())
    }

    #[test]
    fn a_store_records_its_kind_and_format() {
        let folder = tempfile::tempdir().unwrap();
        drop(open(folder.path(), "air", &OTHER).unwrap());

        let path = folder.path().join("air.redb");
        assert_eq!(
            [metadata(&path, "kind"), metadata(&path, "format")],
            [Some("other".to_owned()), Some("1".to_owned())]
        );
    }

    #[test]
    fn a_new_store_records_what_its_creation_writes_and_a_found_one_writes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let create = |transaction: &WriteTransaction| -> Result<(), redb::Error> {
            record(transaction, OtherKey::Station, "north")?;
            transaction.open_table(READINGS)?.insert("pm10", 12)?;
            Ok(())
        };

        let created = StoreFile::open(folder.path(), cursor("air"), &OTHER, create).unwrap();
        assert!(matches!(&created, OpenedStore::Created(file) if file.recorded(OtherKey::Station).unwrap().as_deref() == Some("north")));
        drop(created);
        let found = StoreFile::open(folder.path(), cursor("air"), &OTHER, |_| Err(StorageError::DatabaseClosed.into())).unwrap();

        let OpenedStore::Found(file) = found else {
            panic!("the store was created again");
        };
        assert_eq!(file.recorded(OtherKey::Station).unwrap().as_deref(), Some("north"));
        assert_eq!(file.recorded(OtherKey::District).unwrap(), None);
        assert_eq!(file.read().unwrap().open_table(READINGS).unwrap().get("pm10").unwrap().unwrap().value(), 12);
    }

    #[test]
    fn a_creation_that_fails_leaves_a_new_store_to_the_next_open() {
        let folder = tempfile::tempdir().unwrap();

        let failed = StoreFile::open(folder.path(), cursor("air"), &OTHER, |_| Err(StorageError::DatabaseClosed.into()));

        assert_eq!(refusal(failed), "cursor 'air' cannot be read or written");
        assert!(matches!(
            StoreFile::open(folder.path(), cursor("air"), &OTHER, |_| Ok(())).unwrap(),
            OpenedStore::Created(_)
        ));
    }

    #[test]
    fn a_store_of_another_kind_is_refused_naming_it() {
        let folder = tempfile::tempdir().unwrap();
        drop(open(folder.path(), "air", &SENSORTHINGS).unwrap());

        let expected = "cursor 'air' belongs to an input of kind 'sensorthings', not to an input of the other kind";
        assert_eq!(refusal(open(folder.path(), "air", &OTHER)), expected);
        assert_eq!(refusal(StoreFile::open_existing(folder.path(), cursor("air"), &OTHER)), expected);
    }

    #[test]
    fn a_store_of_another_format_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        drop(
            open(
                folder.path(),
                "air",
                &CursorKind::new("other", StoreFormat::new(2), "an input of the other kind"),
            )
            .unwrap(),
        );

        let expected = "cursor 'air' is stored in format 2, and this version of Cassiopeia reads format 1";
        assert_eq!(refusal(open(folder.path(), "air", &OTHER)), expected);
        assert_eq!(refusal(StoreFile::open_existing(folder.path(), cursor("air"), &OTHER)), expected);
    }

    #[test]
    fn a_file_that_is_no_store_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("air.redb");
        let database = Database::create(&path).unwrap();
        let transaction = database.begin_write().unwrap();
        transaction.open_table(READINGS).unwrap().insert("pm10", 1).unwrap();
        transaction.commit().unwrap();
        drop(database);

        let expected = format!("cursor 'air' cannot be opened: '{}' is no cursor store", path.display());
        assert_eq!(refusal(open(folder.path(), "air", &OTHER)), expected);
        assert_eq!(refusal(StoreFile::open_existing(folder.path(), cursor("air"), &OTHER)), expected);
    }

    #[test]
    fn an_existing_store_that_holds_no_table_is_no_store() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("air.redb");
        drop(Database::create(&path).unwrap());

        assert_eq!(
            refusal(StoreFile::open_existing(folder.path(), cursor("air"), &OTHER)),
            format!("cursor 'air' cannot be opened: '{}' is no cursor store", path.display())
        );
    }

    #[test]
    fn a_second_open_is_refused_as_in_use() {
        let folder = tempfile::tempdir().unwrap();
        let held = open(folder.path(), "air", &OTHER).unwrap();

        assert_eq!(refusal(open(folder.path(), "air", &OTHER)), "cursor 'air' is in use by a running job");
        assert_eq!(
            refusal(StoreFile::open_existing(folder.path(), cursor("air"), &OTHER)),
            "cursor 'air' is in use by a running job"
        );
        drop(held);
        assert!(open(folder.path(), "air", &OTHER).is_ok());
    }

    #[test]
    fn a_missing_folder_is_created_on_first_open() {
        let folder = tempfile::tempdir().unwrap();
        let nested = folder.path().join("cursors");

        let file = open(&nested, "air", &OTHER).unwrap();

        assert!(nested.is_dir());
        assert!(nested.join("air.redb").is_file());
        assert_eq!(file.path(), nested.join("air.redb"));
        assert_eq!(file.cursor(), &cursor("air"));
    }

    #[test]
    fn a_folder_that_cannot_be_created_is_named() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("cursors");
        fs::write(&file, "").unwrap();

        let refused = open(&file.join("nested"), "air", &OTHER);

        assert!(matches!(refused, Err(StoreError::CreateFolder { .. })), "{refused:?}");
    }

    #[test]
    fn an_absent_cursor_is_not_found() {
        let folder = tempfile::tempdir().unwrap();

        assert_eq!(
            refusal(StoreFile::open_existing(folder.path(), cursor("nope"), &OTHER)),
            format!("cursor 'nope' does not exist in '{}'", folder.path().display())
        );
        assert!(!folder.path().join("nope.redb").exists());
    }

    #[test]
    fn a_change_that_fails_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let file = open(folder.path(), "air", &OTHER).unwrap();

        let failed = file.rewrite(|transaction| {
            record(transaction, OtherKey::Station, "south").map_err(StoreError::storage(file.cursor()))?;
            Err(StoreError::InUse { cursor: cursor("air") })
        });
        file.rewrite(|transaction| record(transaction, OtherKey::District, "east").map_err(StoreError::storage(file.cursor())))
            .unwrap();

        assert_eq!(refusal(failed), "cursor 'air' is in use by a running job");
        assert_eq!(file.recorded(OtherKey::Station).unwrap(), None);
        assert_eq!(file.recorded(OtherKey::District).unwrap().as_deref(), Some("east"));
    }
}
