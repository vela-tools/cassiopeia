use crate::{
    broker_tenant::BrokerTenant,
    committed_cursor::CommittedCursor,
    cursor_store_error::NgsiV2CursorError,
    cursor_update::CursorUpdate,
    position::Position,
    position_tables::{POSITION, SEEN, read_position, write_position},
    reset::reset,
    store_metadata::{NGSI_V2, record_broker, record_selection, recorded_broker, recorded_selection},
};
use cassiopeia_cursor_store::{
    cursor_name::CursorName,
    cursors_folder::stores_of,
    reset_target::ResetTarget,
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
    /// The broker and the tenant the store's position was read from.
    broker: BrokerTenant,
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
        Ok(NgsiV2CursorStore { file, broker: requested })
    }

    /// Opens the cursor `cursor` in `folder`, which must already exist, whatever broker and tenant it
    /// records, as an inspection does.
    ///
    /// # Errors
    ///
    /// Returns [`NgsiV2CursorError::Store`] with [`StoreError::NotFound`] when `folder` holds no store
    /// for `cursor`, and the errors of [`NgsiV2CursorStore::open`] but
    /// [`NgsiV2CursorError::OtherBroker`] and [`StoreError::CreateFolder`].
    pub fn open_existing(folder: &Path, cursor: CursorName) -> Result<NgsiV2CursorStore, NgsiV2CursorError> {
        NgsiV2CursorStore::recorded(StoreFile::open_existing(folder, cursor, &NGSI_V2)?)
    }

    /// The NGSI-v2 cursor stores in `folder`, by ascending cursor name, each opened as
    /// [`NgsiV2CursorStore::open_existing`] opens it when the iterator reaches it, so a caller that
    /// drops each store before the next holds one at a time.
    ///
    /// A store of another kind of input is left out, and so is a file whose name names no cursor. A
    /// folder that does not exist holds no store, as before the first incremental run.
    ///
    /// # Errors
    ///
    /// Returns [`NgsiV2CursorError::Store`] with [`StoreError::ReadFolder`] when the folder cannot be
    /// read. Each store is then opened with the errors of [`NgsiV2CursorStore::open_existing`], but
    /// [`StoreError::OtherKind`].
    pub fn list(folder: &Path) -> Result<impl Iterator<Item = Result<NgsiV2CursorStore, NgsiV2CursorError>>, NgsiV2CursorError> {
        Ok(stores_of(folder, &NGSI_V2)?.map(|file| NgsiV2CursorStore::recorded(file?)))
    }

    /// The cursor the store keeps.
    #[must_use]
    pub const fn cursor(&self) -> &CursorName {
        self.file.cursor()
    }

    /// The store's file, `<folder>/<cursor>.redb`.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.file.path()
    }

    /// The broker and the tenant the store's position was read from.
    #[must_use]
    pub const fn broker(&self) -> &BrokerTenant {
        &self.broker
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

    /// Resets the position the store holds to `target`, in one write transaction that writes the
    /// position alone, so the store keeps its API root, its tenant and the selection it recorded.
    ///
    /// A reset to an instant gives a store that holds no position one, and a reset never reads the
    /// position it replaces.
    ///
    /// # Errors
    ///
    /// Returns [`NgsiV2CursorError::UnwritablePosition`] when the position cannot be encoded, and
    /// [`NgsiV2CursorError::Store`] with [`StoreError::Storage`] when the database fails. The store is
    /// then left as it was.
    pub fn reset(&self, target: ResetTarget) -> Result<(), NgsiV2CursorError> {
        let cursor = self.file.cursor();
        self.file.rewrite(|transaction| write_position(transaction, reset(target).as_ref(), cursor))
    }

    /// The NGSI-v2 store `file`, of the broker and the tenant it records.
    fn recorded(file: StoreFile) -> Result<NgsiV2CursorStore, NgsiV2CursorError> {
        let broker = recorded_broker(&file)?;
        Ok(NgsiV2CursorStore { file, broker })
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
        broker_tenant::BrokerTenant,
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
        reset_target::ResetTarget,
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

    /// Asserts that the store `madrid-air` of `folder` records the broker, the tenant and the
    /// selection [`store_with_a_position`] gives it.
    fn assert_records_its_broker_and_selection(folder: &Path) {
        assert_eq!(
            recorded(folder, &["api-root", "tenant", "selection"]),
            [Some(ROOT), Some("smartcity"), Some(r#"{"types":["Device"]}"#)].map(|text| text.map(str::to_owned))
        );
    }

    /// What a store with a position holds once a handle opened as the cursor commands open it has
    /// reset it to `target`, after asserting that the reset kept its broker and its selection.
    fn reset_to(target: ResetTarget) -> CommittedCursor {
        let folder = tempfile::tempdir().unwrap();
        drop(store_with_a_position(&folder));
        let store = NgsiV2CursorStore::open_existing(folder.path(), cursor()).unwrap();

        store.reset(target).unwrap();

        let committed = store.committed().unwrap();
        drop(store);
        assert_records_its_broker_and_selection(folder.path());
        committed
    }

    #[test]
    fn a_store_records_its_broker_and_selection() {
        let folder = tempfile::tempdir().unwrap();
        drop(store_with_a_position(&folder));

        assert_records_its_broker_and_selection(folder.path());
    }

    #[test]
    fn an_existing_store_opens_as_the_broker_and_the_tenant_it_records() {
        let folder = tempfile::tempdir().unwrap();
        drop(open(folder.path()).unwrap());

        let store = NgsiV2CursorStore::open_existing(folder.path(), cursor()).unwrap();

        assert_eq!(store.cursor(), &cursor());
        assert_eq!(store.path(), folder.path().join("madrid-air.redb"));
        assert_eq!(store.broker(), &BrokerTenant::new(root(ROOT), Some(tenant("smartcity"))));
    }

    #[test]
    fn a_reset_removes_the_position() {
        assert_eq!(reset_to(ResetTarget::InitialPoint), CommittedCursor::new(None, Some(device())));
    }

    #[test]
    fn a_reset_to_an_instant_gives_a_store_that_never_committed_a_position_without_a_selection() {
        let folder = tempfile::tempdir().unwrap();
        drop(open(folder.path()).unwrap());
        let store = NgsiV2CursorStore::open_existing(folder.path(), cursor()).unwrap();

        store.reset(ResetTarget::HighWater(at("09:00:00"))).unwrap();

        assert_eq!(
            store.committed().unwrap(),
            CommittedCursor::new(Some(Position::new(at("09:00:00"), seen(&[]))), None)
        );
    }

    #[test]
    fn a_reset_to_an_instant_sets_the_mark_and_clears_what_was_seen() {
        assert_eq!(
            reset_to(ResetTarget::HighWater(at("09:00:00"))),
            CommittedCursor::new(Some(Position::new(at("09:00:00"), seen(&[]))), Some(device()))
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
