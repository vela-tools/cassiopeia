use crate::reset::IdText;
use cassiopeia_cursor_store::{cursor_name::CursorName, store_error::StoreError};
use cassiopeia_sensorthings::{
    read_stream::ReadStreamKind,
    service_root::{ServiceRoot, ServiceRootError},
};
use rmp_serde::{decode, encode};
use thiserror::Error;

/// Why a SensorThings cursor store cannot be opened, read or written.
#[derive(Debug, Error)]
pub enum CursorStoreError {
    /// The cursors folder, the store's file or its lock refuses the store, it is no SensorThings store
    /// of the format this version of Cassiopeia reads, or its database fails.
    #[error(transparent)]
    Store(#[from] StoreError),

    /// The store keeps the positions of another server.
    #[error("cursor '{cursor}' keeps the read positions of '{stored}', not of '{requested}': name another cursor for '{requested}'")]
    OtherServiceRoot {
        /// The cursor.
        cursor: CursorName,
        /// The service root the store records. Boxed so a root does not enlarge every `Result` of
        /// the store.
        stored: Box<ServiceRoot>,
        /// The service root the store was opened for.
        requested: Box<ServiceRoot>,
    },

    /// The store records a service root that is none.
    #[error("cursor '{cursor}' records a service root that is none")]
    UnreadableServiceRoot {
        /// The cursor.
        cursor: CursorName,
        /// Why the recorded root is none.
        #[source]
        source: ServiceRootError,
    },

    /// A position the store holds cannot be decoded.
    #[error("cursor '{cursor}' holds a position that cannot be read")]
    UnreadablePosition {
        /// The cursor.
        cursor: CursorName,
        /// Why the position cannot be decoded.
        #[source]
        source: decode::Error,
    },

    /// A position cannot be encoded.
    #[error("a position of cursor '{cursor}' cannot be written")]
    UnwritablePosition {
        /// The cursor.
        cursor: CursorName,
        /// Why the position cannot be encoded.
        #[source]
        source: encode::Error,
    },

    /// A reset names a data stream or a Thing the store holds no position for.
    #[error("cursor '{cursor}' holds no position for the {} '{id}'", kind.entity())]
    UnknownStream {
        /// The cursor.
        cursor: CursorName,
        /// The kind of stream the reset named.
        kind: ReadStreamKind,
        /// The id of the data stream or the Thing, as the reset named it.
        id: IdText,
    },
}

#[cfg(test)]
mod tests {
    use crate::cursor_store_error::CursorStoreError;
    use cassiopeia_cursor_store::{cursor_name::CursorName, store_error::StoreError};
    use pretty_assertions::assert_eq;
    use redb::StorageError;
    use std::error::Error;

    #[test]
    fn a_refusal_of_the_store_reads_as_the_store_s_own() {
        let cursor = CursorName::try_from("rivm-air".to_owned()).unwrap();
        let error = CursorStoreError::from(StoreError::storage(&cursor)(StorageError::DatabaseClosed));

        assert_eq!(error.to_string(), "cursor 'rivm-air' cannot be read or written");
        assert!(error.source().is_some());
    }
}
