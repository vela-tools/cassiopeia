use crate::cursor_store_error::CursorStoreError;
use cassiopeia_cursor_store::{
    cursor_kind::{CursorKind, StoreFormat},
    store_error::StoreError,
    store_file::StoreFile,
    store_metadata::record,
};
use cassiopeia_sensorthings::service_root::ServiceRoot;
use redb::WriteTransaction;
use strum::IntoStaticStr;

/// The kind a SensorThings store records, and the store format this version of Cassiopeia reads and
/// writes for it.
pub(crate) const SENSORTHINGS: CursorKind = CursorKind::new("sensorthings", StoreFormat::new(1), "a SensorThings input");

/// What a SensorThings store records about itself beside its kind and format, each under its own
/// key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub(crate) enum MetadataKey {
    /// The service root the positions were read from.
    ServiceRoot,
}

/// Records, in a new store, that its positions are read from `root`.
pub(crate) fn record_root(transaction: &WriteTransaction, root: &ServiceRoot) -> Result<(), redb::Error> {
    record(transaction, MetadataKey::ServiceRoot, root.url().as_str())
}

/// The service root the SensorThings store `file` records.
///
/// # Errors
///
/// Returns [`CursorStoreError::UnreadableServiceRoot`] for a recorded root that is none, and
/// [`CursorStoreError::Store`] with [`StoreError::NotACursorStore`] for a store that records no
/// service root, or with [`StoreError::Storage`] when the database fails.
pub(crate) fn recorded_root(file: &StoreFile) -> Result<ServiceRoot, CursorStoreError> {
    let Some(text) = file.recorded(MetadataKey::ServiceRoot)? else {
        return Err(CursorStoreError::Store(StoreError::NotACursorStore {
            // Each error owns the name of the cursor it names, and outlives the store.
            cursor: file.cursor().clone(),
            path: file.path().to_owned(),
        }));
    };
    text.parse().map_err(|source| CursorStoreError::UnreadableServiceRoot {
        // Each error owns the name of the cursor it names, and outlives the store.
        cursor: file.cursor().clone(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        cursor_store::CursorStore,
        store_metadata::{MetadataKey, SENSORTHINGS},
        test_stores::create_store,
    };
    use cassiopeia_cursor_store::{
        cursor_kind::{CursorKind, StoreFormat},
        store_file::StoreFile,
        store_metadata::record,
    };
    use pretty_assertions::assert_eq;
    use std::path::Path;

    const ROOT: &str = "https://api-samenmeten.rivm.nl/v1.0";

    /// Creates the SensorThings store `rivm-air` in `folder`, recording `root` as its service root
    /// when one is given.
    fn create_recording(folder: &Path, root: Option<&str>) {
        drop(
            StoreFile::open(folder, "rivm-air".parse().unwrap(), &SENSORTHINGS, |transaction| {
                root.map_or(Ok(()), |root| record(transaction, MetadataKey::ServiceRoot, root))
            })
            .unwrap(),
        );
    }

    /// The service root the store `rivm-air` of `folder` is found to record, or the message it is
    /// refused with.
    fn checked(folder: &Path) -> Result<String, String> {
        CursorStore::open_existing(folder, "rivm-air".parse().unwrap())
            .map(|store| store.service_root().to_string())
            .map_err(|refusal| refusal.to_string())
    }

    #[test]
    fn metadata_keys_are_written_in_kebab_case() {
        assert_eq!(<&str>::from(MetadataKey::ServiceRoot), "service-root");
    }

    #[test]
    fn a_sensorthings_store_of_format_one_gives_its_root() {
        let folder = tempfile::tempdir().unwrap();
        create_recording(folder.path(), Some(ROOT));

        assert_eq!(checked(folder.path()), Ok(ROOT.to_owned()));
    }

    #[test]
    fn the_kind_is_checked_before_the_format() {
        let folder = tempfile::tempdir().unwrap();
        create_store(
            folder.path(),
            "rivm-air",
            &CursorKind::new("other", StoreFormat::new(7), "an input of another kind"),
        );

        assert_eq!(
            checked(folder.path()),
            Err("cursor 'rivm-air' belongs to an input of kind 'other', not to a SensorThings input".to_owned())
        );
    }

    #[test]
    fn a_missing_record_is_no_cursor_store_and_a_malformed_root_is_named() {
        let unrecorded = tempfile::tempdir().unwrap();
        create_recording(unrecorded.path(), None);
        let malformed = tempfile::tempdir().unwrap();
        create_recording(malformed.path(), Some("https://h.example/api"));

        assert_eq!(
            checked(unrecorded.path()),
            Err(format!(
                "cursor 'rivm-air' cannot be opened: '{}' is no cursor store",
                unrecorded.path().join("rivm-air.redb").display()
            ))
        );
        assert_eq!(
            checked(malformed.path()),
            Err("cursor 'rivm-air' records a service root that is none".to_owned())
        );
    }
}
