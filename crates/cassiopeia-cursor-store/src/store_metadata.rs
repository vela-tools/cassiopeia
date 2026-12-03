use crate::{cursor_kind::CursorKind, cursor_name::CursorName, store_error::StoreError};
use redb::{ReadTransaction, ReadableTable, TableDefinition, TableError, WriteTransaction};
use std::path::Path;
use strum::IntoStaticStr;

/// The table of what a store records about itself, each as text under a text key: the kind of input
/// it belongs to and its format, which every store records, so any kind of input reads a store's
/// kind without knowing its format, and what its kind records beside them.
pub(crate) const METADATA: TableDefinition<&str, &str> = TableDefinition::new("metadata");

/// What every store records about itself, each under its own key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
enum StoreKey {
    /// The kind of input the store belongs to.
    Kind,
    /// The store format of its kind.
    Format,
}

/// What an open finds in a store's file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Found {
    /// No table at all, as in a store created a moment ago: a new store, which records nothing yet.
    Nothing,
    /// A store of the kind and format it is opened as.
    Store,
}

/// Records `value` under `key`, a key of the store's kind, in the metadata of the store whose write
/// transaction `transaction` is.
///
/// A kind names its keys with a type of its own, written in kebab-case. The keys `kind` and `format`
/// are the store's own, which every open checks, and no kind records under them.
///
/// # Errors
///
/// Returns the database failure when the metadata cannot be written.
pub fn record(transaction: &WriteTransaction, key: impl Into<&'static str>, value: &str) -> Result<(), redb::Error> {
    transaction.open_table(METADATA)?.insert(key.into(), value)?;
    Ok(())
}

/// The text the store whose read transaction `transaction` is records under `key`, or `None` when it
/// records nothing under it.
///
/// # Errors
///
/// Returns the database failure when the metadata cannot be read.
pub(crate) fn recorded(transaction: &ReadTransaction, key: impl Into<&'static str>) -> Result<Option<Box<str>>, redb::Error> {
    Ok(transaction.open_table(METADATA)?.get(key.into())?.map(|value| Box::from(value.value())))
}

/// Records, in a new store, that it belongs to `kind` and is stored in its format.
pub(crate) fn record_kind(transaction: &WriteTransaction, kind: &CursorKind) -> Result<(), redb::Error> {
    record(transaction, StoreKey::Kind, kind.name())?;
    record(transaction, StoreKey::Format, &kind.format().to_string())
}

/// What the store whose read transaction `transaction` is holds, opened as a store of `kind`, for
/// the cursor `cursor` whose file is `path`.
///
/// The kind is checked before the format, because another kind of input numbers its formats its own
/// way.
///
/// # Errors
///
/// Returns [`StoreError::OtherKind`] for a store of another kind of input,
/// [`StoreError::UnsupportedFormat`] for a store of another format, [`StoreError::NotACursorStore`]
/// for a database that holds tables but no metadata table, or a metadata table that records no kind
/// or no format, and [`StoreError::Storage`] when the database fails.
pub(crate) fn found(transaction: &ReadTransaction, kind: &CursorKind, cursor: &CursorName, path: &Path) -> Result<Found, StoreError> {
    // Each error owns the name of the cursor it names, and outlives the store.
    let not_a_store = || StoreError::NotACursorStore {
        cursor: cursor.clone(),
        path: path.to_owned(),
    };
    let table = match transaction.open_table(METADATA) {
        Ok(table) => table,
        Err(TableError::TableDoesNotExist(_)) => {
            let holds_tables = transaction.list_tables().map_err(StoreError::storage(cursor))?.next().is_some()
                || transaction.list_multimap_tables().map_err(StoreError::storage(cursor))?.next().is_some();
            return if holds_tables { Err(not_a_store()) } else { Ok(Found::Nothing) };
        }
        Err(other) => return Err(StoreError::storage(cursor)(other)),
    };
    let text = |key: StoreKey| -> Result<Option<Box<str>>, StoreError> {
        Ok(table
            .get(<&str>::from(key))
            .map_err(StoreError::storage(cursor))?
            .map(|value| Box::from(value.value())))
    };
    match text(StoreKey::Kind)? {
        None => return Err(not_a_store()),
        Some(recorded) if &*recorded != kind.name() => {
            return Err(StoreError::OtherKind {
                cursor: cursor.clone(),
                kind: recorded,
                opened_as: *kind,
            });
        }
        Some(_) => {}
    }
    match text(StoreKey::Format)? {
        None => Err(not_a_store()),
        Some(recorded) if *recorded != *kind.format().to_string() => Err(StoreError::UnsupportedFormat {
            cursor: cursor.clone(),
            format: recorded,
            read: kind.format(),
        }),
        Some(_) => Ok(Found::Store),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        cursor_kind::{CursorKind, StoreFormat},
        cursor_name::CursorName,
        store_metadata::{Found, StoreKey, found, record},
    };
    use pretty_assertions::assert_eq;
    use redb::{Database, ReadableDatabase};
    use std::path::Path;

    const OTHER: CursorKind = CursorKind::new("other", StoreFormat::new(1), "an input of the other kind");

    /// What a store whose metadata holds `entries` is found to be when it is opened as [`OTHER`], or
    /// the message it is refused with.
    fn found_in(entries: &[(StoreKey, &str)]) -> Result<Found, String> {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::create(folder.path().join("air.redb")).unwrap();
        let transaction = database.begin_write().unwrap();
        for (key, value) in entries {
            record(&transaction, *key, value).unwrap();
        }
        transaction.commit().unwrap();
        let cursor = CursorName::try_from("air".to_owned()).unwrap();
        found(&database.begin_read().unwrap(), &OTHER, &cursor, Path::new("/cursors/air.redb")).map_err(|refusal| refusal.to_string())
    }

    #[test]
    fn metadata_keys_are_written_in_kebab_case() {
        assert_eq!(<&str>::from(StoreKey::Kind), "kind");
        assert_eq!(<&str>::from(StoreKey::Format), "format");
    }

    #[test]
    fn a_store_of_the_kind_and_format_opened_as_is_found() {
        assert_eq!(found_in(&[(StoreKey::Kind, "other"), (StoreKey::Format, "1")]), Ok(Found::Store));
    }

    #[test]
    fn a_file_that_holds_no_table_is_a_new_store() {
        assert_eq!(found_in(&[]), Ok(Found::Nothing));
    }

    #[test]
    fn the_kind_is_checked_before_the_format() {
        assert_eq!(
            found_in(&[(StoreKey::Kind, "sensorthings"), (StoreKey::Format, "7")]),
            Err("cursor 'air' belongs to an input of kind 'sensorthings', not to an input of the other kind".to_owned())
        );
    }

    #[test]
    fn a_format_is_compared_as_written() {
        assert_eq!(
            found_in(&[(StoreKey::Kind, "other"), (StoreKey::Format, "01")]),
            Err("cursor 'air' is stored in format 01, and this version of Cassiopeia reads format 1".to_owned())
        );
    }

    #[test]
    fn a_missing_kind_or_format_is_no_cursor_store() {
        let not_a_store = Err("cursor 'air' cannot be opened: '/cursors/air.redb' is no cursor store".to_owned());

        assert_eq!(found_in(&[(StoreKey::Format, "1")]), not_a_store);
        assert_eq!(found_in(&[(StoreKey::Kind, "other")]), not_a_store);
    }
}
