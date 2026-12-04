use crate::{broker_tenant::BrokerTenant, cursor_store_error::NgsiV2CursorError};
use cassiopeia_cursor_store::{
    cursor_kind::{CursorKind, StoreFormat},
    cursor_name::CursorName,
    store_error::StoreError,
    store_file::StoreFile,
    store_metadata::{record, recorded},
};
use cassiopeia_ngsi_v2::{api_root::ApiRoot, selection::canonical_selection::CanonicalSelection, tenancy::tenant::Tenant};
use redb::{ReadTransaction, WriteTransaction};
use strum::IntoStaticStr;
use url::Url;

/// The kind an NGSI-v2 store records, and the store format this version of Cassiopeia reads and
/// writes for it.
pub(crate) const NGSI_V2: CursorKind = CursorKind::new("ngsi-v2", StoreFormat::new(1), "an NGSI-v2 input");

/// What an NGSI-v2 store records about itself beside its kind and format, each under its own key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub(crate) enum MetadataKey {
    /// The API root of the broker the position was read from.
    ApiRoot,
    /// The tenant the position was read from, or an empty text for the default tenant.
    Tenant,
    /// The canonical text of the selection the position was read with, from the first commit on.
    Selection,
}

/// Records, in a new store, that its position is read from `broker`.
pub(crate) fn record_broker(transaction: &WriteTransaction, broker: &BrokerTenant) -> Result<(), redb::Error> {
    record(transaction, MetadataKey::ApiRoot, broker.root().url().as_str())?;
    record(transaction, MetadataKey::Tenant, broker.tenant().map_or("", Tenant::as_str))
}

/// Records that the position the store holds was read with `selection`.
pub(crate) fn record_selection(transaction: &WriteTransaction, selection: &CanonicalSelection) -> Result<(), redb::Error> {
    record(transaction, MetadataKey::Selection, selection.as_str())
}

/// The broker and the tenant the NGSI-v2 store `file` records.
///
/// # Errors
///
/// Returns [`NgsiV2CursorError::UnreadableApiRoot`] or [`NgsiV2CursorError::UnreadableTenant`] for
/// a recorded root or tenant that is none, and [`NgsiV2CursorError::Store`] with
/// [`StoreError::NotACursorStore`] for a store that records neither, or with
/// [`StoreError::Storage`] when the database fails.
pub(crate) fn recorded_broker(file: &StoreFile) -> Result<BrokerTenant, NgsiV2CursorError> {
    let (Some(root), Some(tenant)) = (file.recorded(MetadataKey::ApiRoot)?, file.recorded(MetadataKey::Tenant)?) else {
        return Err(NgsiV2CursorError::Store(StoreError::NotACursorStore {
            // Each error owns the name of the cursor it names, and outlives the store.
            cursor: file.cursor().clone(),
            path: file.path().to_owned(),
        }));
    };
    let Some(root) = Url::parse(&root).ok().and_then(|url| ApiRoot::try_from(url).ok()) else {
        return Err(NgsiV2CursorError::UnreadableApiRoot {
            // Each error owns the name of the cursor it names, and outlives the store.
            cursor: file.cursor().clone(),
            recorded: root,
        });
    };
    let tenant = match tenant.as_ref() {
        "" => None,
        named => Some(Tenant::try_from(named.to_owned()).map_err(|source| NgsiV2CursorError::UnreadableTenant {
            // Each error owns the name of the cursor it names, and outlives the store.
            cursor: file.cursor().clone(),
            source,
        })?),
    };
    Ok(BrokerTenant::new(root, tenant))
}

/// The selection the NGSI-v2 store of the cursor `cursor`, as its read transaction `transaction`
/// sees it, recorded with its last commit, or `None` before its first.
///
/// # Errors
///
/// Returns [`StoreError::Storage`] when the database fails.
pub(crate) fn recorded_selection(transaction: &ReadTransaction, cursor: &CursorName) -> Result<Option<CanonicalSelection>, StoreError> {
    Ok(recorded(transaction, MetadataKey::Selection)
        .map_err(StoreError::storage(cursor))?
        .map(CanonicalSelection::from))
}

#[cfg(test)]
mod tests {
    use crate::{
        cursor_store::NgsiV2CursorStore,
        store_metadata::{MetadataKey, NGSI_V2},
        test_cursor::create_store,
    };
    use cassiopeia_cursor_store::{
        cursor_kind::{CursorKind, StoreFormat},
        store_file::StoreFile,
        store_metadata::record,
    };
    use cassiopeia_ngsi_v2::api_root::ApiRoot;
    use pretty_assertions::assert_eq;
    use std::path::Path;
    use url::Url;

    /// Creates the NGSI-v2 store `madrid-air` in `folder`, recording `root` and `tenant` when they
    /// are given.
    fn create_recording(folder: &Path, root: Option<&str>, tenant: Option<&str>) {
        drop(
            StoreFile::open(folder, "madrid-air".parse().unwrap(), &NGSI_V2, |transaction| {
                if let Some(root) = root {
                    record(transaction, MetadataKey::ApiRoot, root)?;
                }
                tenant.map_or(Ok(()), |tenant| record(transaction, MetadataKey::Tenant, tenant))
            })
            .unwrap(),
        );
    }

    /// The message opening the store `madrid-air` of `folder` for `https://h.example/v2` and the
    /// default tenant is refused with, if it is.
    fn refusal(folder: &Path) -> Option<String> {
        let root = ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap();
        NgsiV2CursorStore::open(folder, "madrid-air".parse().unwrap(), root, None)
            .err()
            .map(|refusal| refusal.to_string())
    }

    #[test]
    fn metadata_keys_are_written_in_kebab_case() {
        for (key, text) in [
            (MetadataKey::ApiRoot, "api-root"),
            (MetadataKey::Tenant, "tenant"),
            (MetadataKey::Selection, "selection"),
        ] {
            assert_eq!(<&str>::from(key), text);
        }
    }

    #[test]
    fn a_store_of_the_root_and_the_default_tenant_opens() {
        let folder = tempfile::tempdir().unwrap();
        create_recording(folder.path(), Some("https://h.example/v2"), Some(""));

        assert_eq!(refusal(folder.path()), None);
    }

    #[test]
    fn the_kind_is_checked_before_the_format() {
        let folder = tempfile::tempdir().unwrap();
        create_store(
            folder.path(),
            "madrid-air",
            &CursorKind::new("sensorthings", StoreFormat::new(7), "a SensorThings input"),
        );

        assert_eq!(
            refusal(folder.path()),
            Some("cursor 'madrid-air' belongs to an input of kind 'sensorthings', not to an NGSI-v2 input".to_owned())
        );
    }

    #[test]
    fn a_missing_record_is_no_cursor_store_and_a_malformed_root_or_tenant_is_named() {
        let unrecorded = tempfile::tempdir().unwrap();
        create_recording(unrecorded.path(), Some("https://h.example/v2"), None);
        let malformed_root = tempfile::tempdir().unwrap();
        create_recording(malformed_root.path(), Some("https://h.example/api"), Some(""));
        let malformed_tenant = tempfile::tempdir().unwrap();
        create_recording(malformed_tenant.path(), Some("https://h.example/v2"), Some("Smart City"));

        assert_eq!(
            refusal(unrecorded.path()),
            Some(format!(
                "cursor 'madrid-air' cannot be opened: '{}' is no cursor store",
                unrecorded.path().join("madrid-air.redb").display()
            ))
        );
        assert_eq!(
            refusal(malformed_root.path()),
            Some("cursor 'madrid-air' records an API root that is none: 'https://h.example/api'".to_owned())
        );
        assert_eq!(
            refusal(malformed_tenant.path()),
            Some("cursor 'madrid-air' records a tenant that is none".to_owned())
        );
    }
}
