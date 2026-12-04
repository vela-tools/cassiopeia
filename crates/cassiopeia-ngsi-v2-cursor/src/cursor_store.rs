use crate::{
    broker_tenant::BrokerTenant,
    committed_cursor::CommittedCursor,
    cursor_store_error::NgsiV2CursorError,
    cursor_update::CursorUpdate,
    position::Position,
    position_tables::{POSITION, SEEN, read_position, write_position},
    store_metadata::{NGSI_V2, record_broker, record_selection, recorded_broker, recorded_selection},
};
use cassiopeia_cursor_store::{
    cursor_name::CursorName,
    store_error::StoreError,
    store_file::{OpenedStore, StoreFile},
};
use cassiopeia_ngsi_v2::{api_root::ApiRoot, selection::canonical_selection::CanonicalSelection, tenancy::tenant::Tenant};
use redb::WriteTransaction;
use std::path::Path;

/// The cursor store of one NGSI-v2 input: the read position of the entities it selects from one
/// tenant of one broker, and the selection that position was read with, in one redb database,
/// `<folder>/<cursor>.redb`.
///
/// An open store holds its file exclusively, against every other open in this process and in any
/// other, until it is dropped, so two runs never advance one cursor. A commit is durable once it
/// returns, which redb's default durability gives.
#[derive(Debug)]
pub struct NgsiV2CursorStore {
    /// The store's file, held open.
    file: StoreFile,
}

impl NgsiV2CursorStore {
    /// Opens the cursor `cursor` in `folder` for the input that reads `tenant`, or the default tenant
    /// when none is given, of the broker at `root`, creating the folder and the store when there is
    /// none.
    ///
    /// A store opens whatever selection it recorded: a changed selection is no error, and the read
    /// decides what to make of it.
    ///
    /// # Errors
    ///
    /// Returns [`NgsiV2CursorError::OtherBroker`] for a store of another broker or tenant,
    /// [`NgsiV2CursorError::UnreadableApiRoot`] or [`NgsiV2CursorError::UnreadableTenant`] for a store
    /// that records an API root or a tenant that is none, and [`NgsiV2CursorError::Store`] with
    /// [`StoreError::InUse`] while another handle holds the store,
    /// with [`StoreError::OtherKind`] or [`StoreError::UnsupportedFormat`] for a store of another
    /// kind of input or another format, with [`StoreError::NotACursorStore`] for a file that is no
    /// cursor store, with [`StoreError::CreateFolder`] when the folder cannot be created, and with
    /// [`StoreError::Storage`] when the database fails.
    pub fn open(folder: &Path, cursor: CursorName, root: ApiRoot, tenant: Option<Tenant>) -> Result<NgsiV2CursorStore, NgsiV2CursorError> {
        let requested = BrokerTenant::new(root, tenant);
        let opened = StoreFile::open(folder, cursor, &NGSI_V2, |transaction| {
            record_broker(transaction, &requested)?;
            transaction.open_table(POSITION)?;
            transaction.open_table(SEEN)?;
            Ok(())
        })?;
        let file = match opened {
            OpenedStore::Created(file) => file,
            OpenedStore::Found(file) => {
                let stored = recorded_broker(&file)?;
                if stored != requested {
                    return Err(NgsiV2CursorError::OtherBroker {
                        // The error outlives the store it names.
                        cursor: file.cursor().clone(),
                        stored: Box::new(stored),
                        requested: Box::new(requested),
                    });
                }
                file
            }
        };
        Ok(NgsiV2CursorStore { file })
    }

    /// What the store holds: its position and the selection it recorded, both as one read
    /// transaction sees them.
    ///
    /// # Errors
    ///
    /// Returns [`NgsiV2CursorError::UnreadablePosition`] when the position cannot be decoded, and
    /// [`NgsiV2CursorError::Store`] with [`StoreError::Storage`] when the database fails.
    pub fn committed(&self) -> Result<CommittedCursor, NgsiV2CursorError> {
        let cursor = self.file.cursor();
        let transaction = self.file.read()?;
        let position = transaction.open_table(POSITION).map_err(StoreError::storage(cursor))?;
        let seen = transaction.open_table(SEEN).map_err(StoreError::storage(cursor))?;
        Ok(CommittedCursor::new(
            read_position(&position, &seen, cursor)?,
            recorded_selection(&transaction, cursor)?,
        ))
    }

    /// Applies `update` to the position the store holds, and records the update's selection with
    /// it, in one write transaction that reads the position it changes.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`NgsiV2CursorStore::committed`], and
    /// [`NgsiV2CursorError::UnwritablePosition`] when the position cannot be encoded. The store is
    /// then left as it was.
    pub fn commit(&self, update: CursorUpdate) -> Result<(), NgsiV2CursorError> {
        let cursor = self.file.cursor();
        self.file.rewrite(|transaction| {
            let held = {
                let position = transaction.open_table(POSITION).map_err(StoreError::storage(cursor))?;
                let seen = transaction.open_table(SEEN).map_err(StoreError::storage(cursor))?;
                read_position(&position, &seen, cursor)?
            };
            let (position, selection) = update.apply(held);
            write_cursor(transaction, position.as_ref(), &selection, cursor)
        })
    }
}

/// Writes `position`, or no position, and the selection it is true for, `selection`, into the store
/// of the cursor `cursor` whose write transaction `transaction` is.
fn write_cursor(
    transaction: &WriteTransaction,
    position: Option<&Position>,
    selection: &CanonicalSelection,
    cursor: &CursorName,
) -> Result<(), NgsiV2CursorError> {
    write_position(transaction, position, cursor)?;
    record_selection(transaction, selection).map_err(StoreError::storage(cursor))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{
        committed_cursor::CommittedCursor,
        cursor_store::{NgsiV2CursorStore, write_cursor},
        cursor_store_error::NgsiV2CursorError,
        cursor_update::{CursorUpdate, PositionChange},
        position::Position,
        test_cursor::{at, create_store, minute, seen},
    };
    use cassiopeia_cursor_store::{
        cursor_kind::{CursorKind, StoreFormat},
        cursor_name::CursorName,
        store_error::StoreError,
    };
    use cassiopeia_ngsi_v2::{api_root::ApiRoot, selection::canonical_selection::CanonicalSelection, tenancy::tenant::Tenant};
    use pretty_assertions::assert_eq;
    use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
    use std::path::Path;
    use tempfile::TempDir;
    use url::Url;

    const ROOT: &str = "https://h.example/v2";

    fn cursor() -> CursorName {
        CursorName::try_from("madrid-air".to_owned()).unwrap()
    }

    fn root(text: &str) -> ApiRoot {
        ApiRoot::try_from(Url::parse(text).unwrap()).unwrap()
    }

    fn tenant(text: &str) -> Tenant {
        Tenant::try_from(text.to_owned()).unwrap()
    }

    fn device() -> CanonicalSelection {
        CanonicalSelection::from(Box::<str>::from(r#"{"types":["Device"]}"#))
    }

    /// Opens `madrid-air` in `folder` for the tenant `smartcity` of `https://h.example/v2`.
    fn open(folder: &Path) -> Result<NgsiV2CursorStore, NgsiV2CursorError> {
        NgsiV2CursorStore::open(folder, cursor(), root(ROOT), Some(tenant("smartcity")))
    }

    /// The message `outcome` failed with.
    fn refusal<T>(outcome: Result<T, NgsiV2CursorError>) -> String {
        outcome.err().map(|error| error.to_string()).unwrap_or_default()
    }

    /// A store of `folder` holding the mark `09:58:10.004` and E2 seen at it, for `types: ["Device"]`.
    fn store_with_a_position(folder: &TempDir) -> NgsiV2CursorStore {
        let store = open(folder.path()).unwrap();
        store
            .commit(CursorUpdate::new(device(), minute(), seen(&[("E2", "09:58:10.004")]), PositionChange::Advance))
            .unwrap();
        store
    }

    /// The texts the store `madrid-air` of `folder` records under `keys`, each `None` when it
    /// records nothing under it.
    fn recorded(folder: &Path, keys: &[&str]) -> Vec<Option<String>> {
        let database = Database::open(folder.join("madrid-air.redb")).unwrap();
        let transaction = database.begin_read().unwrap();
        let metadata = transaction.open_table(TableDefinition::<&str, &str>::new("metadata")).unwrap();
        keys.iter()
            .map(|key| metadata.get(*key).unwrap().map(|value| value.value().to_owned()))
            .collect()
    }

    #[test]
    fn a_new_store_has_no_position() {
        let folder = tempfile::tempdir().unwrap();
        let nested = folder.path().join("cursors");
        let store = open(&nested).unwrap();

        assert_eq!(store.committed().unwrap(), CommittedCursor::default());
        drop(store);
        assert_eq!(
            recorded(&nested, &["kind", "format", "api-root", "tenant", "selection"]),
            [Some("ngsi-v2"), Some("1"), Some(ROOT), Some("smartcity"), None].map(|text| text.map(str::to_owned))
        );
    }

    #[test]
    fn a_store_records_its_broker_and_selection() {
        let folder = tempfile::tempdir().unwrap();
        drop(store_with_a_position(&folder));

        assert_eq!(
            recorded(folder.path(), &["api-root", "tenant", "selection"]),
            [Some(ROOT), Some("smartcity"), Some(r#"{"types":["Device"]}"#)].map(|text| text.map(str::to_owned))
        );
    }

    #[test]
    fn the_default_tenant_is_recorded_as_an_empty_text() {
        let folder = tempfile::tempdir().unwrap();
        drop(NgsiV2CursorStore::open(folder.path(), cursor(), root(ROOT), None).unwrap());

        assert_eq!(recorded(folder.path(), &["tenant"]), [Some(String::new())]);
        assert!(NgsiV2CursorStore::open(folder.path(), cursor(), root(ROOT), None).is_ok());
    }

    #[test]
    fn another_api_root_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        drop(open(folder.path()).unwrap());

        assert_eq!(
            refusal(NgsiV2CursorStore::open(
                folder.path(),
                cursor(),
                root("https://other.example/v2"),
                Some(tenant("smartcity"))
            )),
            "cursor 'madrid-air' keeps the read position of the tenant 'smartcity' of 'https://h.example/v2', not of the tenant 'smartcity' of 'https://other.example/v2': name another cursor for the tenant 'smartcity' of 'https://other.example/v2'"
        );
    }

    #[test]
    fn another_tenant_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        drop(NgsiV2CursorStore::open(folder.path(), cursor(), root(ROOT), Some(tenant("a"))).unwrap());

        for (other, named) in [(Some(tenant("b")), "the tenant 'b'"), (None, "the default tenant")] {
            assert_eq!(
                refusal(NgsiV2CursorStore::open(folder.path(), cursor(), root(ROOT), other)),
                format!(
                    "cursor 'madrid-air' keeps the read position of the tenant 'a' of '{ROOT}', not of {named} of '{ROOT}': name another cursor for {named} of '{ROOT}'"
                )
            );
        }
    }

    #[test]
    fn another_selection_is_not_refused() {
        let folder = tempfile::tempdir().unwrap();
        drop(store_with_a_position(&folder));

        let reopened = open(folder.path()).unwrap();

        assert_eq!(reopened.committed().unwrap().selection(), Some(&device()));
    }

    #[test]
    fn a_second_handle_is_refused_while_one_is_open() {
        let folder = tempfile::tempdir().unwrap();
        let held = open(folder.path()).unwrap();

        assert_eq!(refusal(open(folder.path())), "cursor 'madrid-air' is in use by a running job");
        drop(held);
        assert!(open(folder.path()).is_ok());
    }

    #[test]
    fn a_committed_update_survives_reopening() {
        let folder = tempfile::tempdir().unwrap();
        let store = store_with_a_position(&folder);
        let committed = store.committed().unwrap();
        drop(store);

        assert_eq!(
            committed,
            CommittedCursor::new(Some(Position::new(at("09:58:10.004"), seen(&[("E2", "09:58:10.004")]))), Some(device()))
        );
        assert_eq!(open(folder.path()).unwrap().committed().unwrap(), committed);
    }

    #[test]
    fn a_commit_is_one_transaction() {
        let folder = tempfile::tempdir().unwrap();
        let store = store_with_a_position(&folder);
        let before = store.committed().unwrap();

        let alert = CanonicalSelection::from(Box::<str>::from(r#"{"types":["Alert"]}"#));

        let interrupted = store.file.rewrite(|transaction| {
            write_cursor(transaction, None, &alert, &cursor())?;
            Err(NgsiV2CursorError::Store(StoreError::InUse { cursor: cursor() }))
        });

        assert!(interrupted.is_err());
        assert_eq!(store.committed().unwrap(), before);
    }

    #[test]
    fn a_changed_selection_that_wrote_nothing_commits_no_position_and_the_new_selection() {
        let folder = tempfile::tempdir().unwrap();
        let store = store_with_a_position(&folder);
        let alert = CanonicalSelection::from(Box::<str>::from(r#"{"q":"severity==high","types":["Alert"]}"#));

        store
            .commit(CursorUpdate::new(alert.clone(), minute(), seen(&[]), PositionChange::Replace))
            .unwrap();

        assert_eq!(store.committed().unwrap(), CommittedCursor::new(None, Some(alert)));
    }

    #[test]
    fn a_cursor_that_holds_a_sensorthings_store_is_refused_naming_its_kind() {
        let folder = tempfile::tempdir().unwrap();
        create_store(
            folder.path(),
            "madrid-air",
            &CursorKind::new("sensorthings", StoreFormat::new(1), "a SensorThings input"),
        );

        assert_eq!(
            refusal(open(folder.path())),
            "cursor 'madrid-air' belongs to an input of kind 'sensorthings', not to an NGSI-v2 input"
        );
    }

    #[test]
    fn an_unknown_store_format_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        create_store(
            folder.path(),
            "madrid-air",
            &CursorKind::new("ngsi-v2", StoreFormat::new(2), "an NGSI-v2 input"),
        );

        assert_eq!(
            refusal(open(folder.path())),
            "cursor 'madrid-air' is stored in format 2, and this version of Cassiopeia reads format 1"
        );
    }
}
