use crate::{
    cursor_kind::{CursorKind, StoreFormat},
    cursor_name::CursorName,
};
use std::{io, path::PathBuf};
use thiserror::Error;

/// Why a cursor store cannot be opened, listed, read or written, whatever its kind of input.
#[derive(Debug, Error)]
pub enum StoreError {
    /// The cursors folder cannot be created.
    #[error("the cursors folder '{}' cannot be created", folder.display())]
    CreateFolder {
        /// The folder.
        folder: PathBuf,
        /// The failure the operating system reported.
        #[source]
        source: io::Error,
    },

    /// The cursors folder cannot be read, as listing its stores reads it.
    #[error("the cursors folder '{}' cannot be read", folder.display())]
    ReadFolder {
        /// The folder.
        folder: PathBuf,
        /// The failure the operating system reported.
        #[source]
        source: io::Error,
    },

    /// Another handle holds the store, in this process or another.
    #[error("cursor '{cursor}' is in use by a running job")]
    InUse {
        /// The cursor.
        cursor: CursorName,
    },

    /// The cursor must already exist, and the cursors folder holds no store for it.
    #[error("cursor '{cursor}' does not exist in '{}'", folder.display())]
    NotFound {
        /// The cursor.
        cursor: CursorName,
        /// The cursors folder.
        folder: PathBuf,
    },

    /// The store keeps the positions of another kind of input.
    #[error("cursor '{cursor}' belongs to an input of kind '{kind}', not to {}", opened_as.input())]
    OtherKind {
        /// The cursor.
        cursor: CursorName,
        /// The kind of input the store records.
        kind: Box<str>,
        /// The kind the store was opened as.
        opened_as: CursorKind,
    },

    /// The store records a format this version of Cassiopeia does not read for its kind.
    #[error("cursor '{cursor}' is stored in format {format}, and this version of Cassiopeia reads format {read}")]
    UnsupportedFormat {
        /// The cursor.
        cursor: CursorName,
        /// The format the store records.
        format: Box<str>,
        /// The format this version of Cassiopeia reads for the store's kind.
        read: StoreFormat,
    },

    /// The file at the store's path holds no cursor store.
    #[error("cursor '{cursor}' cannot be opened: '{}' is no cursor store", path.display())]
    NotACursorStore {
        /// The cursor.
        cursor: CursorName,
        /// The file.
        path: PathBuf,
    },

    /// The database failed.
    #[error("cursor '{cursor}' cannot be read or written")]
    Storage {
        /// The cursor.
        cursor: CursorName,
        /// The database failure, boxed because a `redb::Error` would enlarge every `Result` of the
        /// store.
        #[source]
        source: Box<redb::Error>,
    },
}

impl StoreError {
    /// What a database failure of the store of `cursor` is reported as.
    pub fn storage<E: Into<redb::Error>>(cursor: &CursorName) -> impl Fn(E) -> StoreError + '_ {
        |error| StoreError::Storage {
            // Each error owns the name of the cursor it names, and outlives the store.
            cursor: cursor.clone(),
            source: Box::new(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{cursor_name::CursorName, store_error::StoreError};
    use pretty_assertions::assert_eq;
    use redb::StorageError;
    use std::error::Error;

    #[test]
    fn a_database_failure_names_the_cursor_and_keeps_its_cause() {
        let cursor = CursorName::try_from("rivm-air".to_owned()).unwrap();
        let error = StoreError::storage(&cursor)(StorageError::DatabaseClosed);

        assert_eq!(error.to_string(), "cursor 'rivm-air' cannot be read or written");
        assert!(error.source().is_some());
    }
}
