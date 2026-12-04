use crate::broker_tenant::BrokerTenant;
use cassiopeia_cursor_store::{cursor_name::CursorName, store_error::StoreError};
use cassiopeia_ngsi_v2::tenancy::tenant::TenantError;
use rmp_serde::{decode, encode};
use thiserror::Error;

/// Why an NGSI-v2 cursor store cannot be opened, read or written.
#[derive(Debug, Error)]
pub enum NgsiV2CursorError {
    /// The cursors folder, the store's file or its lock refuses the store, it is no NGSI-v2 store of
    /// the format this version of Cassiopeia reads, or its database fails.
    #[error(transparent)]
    Store(#[from] StoreError),

    /// The store keeps the position of another broker or another tenant.
    #[error("cursor '{cursor}' keeps the read position of {stored}, not of {requested}: name another cursor for {requested}")]
    OtherBroker {
        /// The cursor.
        cursor: CursorName,
        /// The broker and the tenant the store records. Boxed so they do not enlarge every `Result`
        /// of the store.
        stored: Box<BrokerTenant>,
        /// The broker and the tenant the store was opened for.
        requested: Box<BrokerTenant>,
    },

    /// The store records an API root that is none.
    #[error("cursor '{cursor}' records an API root that is none: '{recorded}'")]
    UnreadableApiRoot {
        /// The cursor.
        cursor: CursorName,
        /// The text the store records.
        recorded: Box<str>,
    },

    /// The store records a tenant that is none.
    #[error("cursor '{cursor}' records a tenant that is none")]
    UnreadableTenant {
        /// The cursor.
        cursor: CursorName,
        /// Why the recorded tenant is none.
        #[source]
        source: TenantError,
    },

    /// The position the store holds cannot be decoded.
    #[error("cursor '{cursor}' holds a position that cannot be read")]
    UnreadablePosition {
        /// The cursor.
        cursor: CursorName,
        /// Why the position cannot be decoded.
        #[source]
        source: decode::Error,
    },

    /// A position cannot be encoded.
    #[error("the position of cursor '{cursor}' cannot be written")]
    UnwritablePosition {
        /// The cursor.
        cursor: CursorName,
        /// Why the position cannot be encoded.
        #[source]
        source: encode::Error,
    },
}

#[cfg(test)]
mod tests {
    use crate::cursor_store_error::NgsiV2CursorError;
    use cassiopeia_cursor_store::{cursor_name::CursorName, store_error::StoreError};
    use pretty_assertions::assert_eq;
    use redb::StorageError;
    use std::error::Error;

    #[test]
    fn a_refusal_of_the_store_reads_as_the_store_s_own() {
        let cursor = CursorName::try_from("madrid-air".to_owned()).unwrap();
        let error = NgsiV2CursorError::from(StoreError::storage(&cursor)(StorageError::DatabaseClosed));

        assert_eq!(error.to_string(), "cursor 'madrid-air' cannot be read or written");
        assert!(error.source().is_some());
    }
}
