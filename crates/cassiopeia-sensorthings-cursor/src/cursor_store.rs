use crate::{
    cursor_store_error::CursorStoreError,
    cursor_update::CursorUpdate,
    positions::Positions,
    positions_table::{POSITIONS, read_positions, write_positions},
    reset::{ResetScope, reset},
    store_metadata::{SENSORTHINGS, record_root, recorded_root},
};
use cassiopeia_cursor_store::{
    cursor_name::CursorName,
    cursors_folder::stores_of,
    reset_target::ResetTarget,
    store_error::StoreError,
    store_file::{OpenedStore, StoreFile},
};
use cassiopeia_sensorthings::service_root::ServiceRoot;
use std::path::Path;

/// The cursor store of one SensorThings input: the read positions of its data streams and Things, in
/// one redb database, `<folder>/<cursor>.redb`.
///
/// An open store holds its file exclusively, against every other open in this process and in any
/// other, until it is dropped, so two runs never advance one cursor. A commit is durable once it
/// returns, which redb's default durability gives.
#[derive(Debug)]
pub struct CursorStore {
    /// The store's file, held open.
    file: StoreFile,
    /// The service root the positions were read from.
    service_root: ServiceRoot,
}

impl CursorStore {
    /// Opens the cursor `cursor` in `folder` for the input that reads `root`, creating the folder
    /// and the store when there is none.
    ///
    /// # Errors
    ///
    /// Returns [`CursorStoreError::OtherServiceRoot`] for a store of another server, and
    /// [`CursorStoreError::Store`] with [`StoreError::InUse`] while another handle holds the store,
    /// with [`StoreError::OtherKind`] or [`StoreError::UnsupportedFormat`] for a store of another
    /// kind of input or another format, with [`StoreError::NotACursorStore`] for a file that is no
    /// cursor store, with [`StoreError::CreateFolder`] when the folder cannot be created, and with
    /// [`StoreError::Storage`] when the database fails.
    pub fn open(folder: &Path, cursor: CursorName, root: ServiceRoot) -> Result<CursorStore, CursorStoreError> {
        let opened = StoreFile::open(folder, cursor, &SENSORTHINGS, |transaction| {
            record_root(transaction, &root)?;
            transaction.open_table(POSITIONS)?;
            Ok(())
        })?;
        let file = match opened {
            OpenedStore::Created(file) => file,
            OpenedStore::Found(file) => {
                let stored = recorded_root(&file)?;
                if stored != root {
                    return Err(CursorStoreError::OtherServiceRoot {
                        // The error outlives the store it names.
                        cursor: file.cursor().clone(),
                        stored: Box::new(stored),
                        requested: Box::new(root),
                    });
                }
                file
            }
        };
        Ok(CursorStore { file, service_root: root })
    }

    /// Opens the cursor `cursor` in `folder`, which must already exist, whatever service root it
    /// records, as an inspection does.
    ///
    /// # Errors
    ///
    /// Returns [`CursorStoreError::Store`] with [`StoreError::NotFound`] when `folder` holds no store
    /// for `cursor`, and the errors of [`CursorStore::open`] but
    /// [`CursorStoreError::OtherServiceRoot`] and [`StoreError::CreateFolder`].
    pub fn open_existing(folder: &Path, cursor: CursorName) -> Result<CursorStore, CursorStoreError> {
        CursorStore::recorded(StoreFile::open_existing(folder, cursor, &SENSORTHINGS)?)
    }

    /// The SensorThings cursor stores in `folder`, by ascending cursor name, each opened as
    /// [`CursorStore::open_existing`] opens it when the iterator reaches it, so a caller that drops
    /// each store before the next holds one at a time.
    ///
    /// A store of another kind of input is left out, and so is a file whose name names no cursor. A
    /// folder that does not exist holds no store, as before the first incremental run.
    ///
    /// # Errors
    ///
    /// Returns [`CursorStoreError::Store`] with [`StoreError::ReadFolder`] when the folder cannot be
    /// read. Each store is then opened with the errors of [`CursorStore::open_existing`], but
    /// [`StoreError::OtherKind`].
    pub fn list(folder: &Path) -> Result<impl Iterator<Item = Result<CursorStore, CursorStoreError>>, CursorStoreError> {
        Ok(stores_of(folder, &SENSORTHINGS)?.map(|file| CursorStore::recorded(file?)))
    }

    /// The cursor the store keeps.
    #[must_use]
    pub const fn cursor(&self) -> &CursorName {
        self.file.cursor()
    }

    /// The service root the store's positions were read from.
    #[must_use]
    pub const fn service_root(&self) -> &ServiceRoot {
        &self.service_root
    }

    /// The store's file, `<folder>/<cursor>.redb`.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.file.path()
    }

    /// The positions the store holds.
    ///
    /// # Errors
    ///
    /// Returns [`CursorStoreError::UnreadablePosition`] when a position cannot be decoded, and
    /// [`CursorStoreError::Store`] with [`StoreError::Storage`] when the database fails.
    pub fn positions(&self) -> Result<Positions, CursorStoreError> {
        let transaction = self.file.read()?;
        let table = transaction.open_table(POSITIONS).map_err(StoreError::storage(self.cursor()))?;
        read_positions(&table, self.cursor())
    }

    /// Moves the positions the store holds past `update`, in one write transaction.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`CursorStore::positions`], and [`CursorStoreError::UnwritablePosition`]
    /// when a position cannot be encoded. The store is then left as it was.
    pub fn commit(&self, update: CursorUpdate) -> Result<(), CursorStoreError> {
        self.rewrite(|positions| Ok(update.apply(positions)))
    }

    /// Resets the positions within `scope` to `target`, in one write transaction.
    ///
    /// # Errors
    ///
    /// Returns [`CursorStoreError::UnknownStream`] when `scope` names a data stream or a Thing the
    /// store holds no position for, and the errors of [`CursorStore::commit`]. The store is then left as it
    /// was.
    pub fn reset(&self, scope: &ResetScope, target: ResetTarget) -> Result<(), CursorStoreError> {
        self.rewrite(|positions| reset(positions, scope, target, self.cursor()))
    }

    /// The SensorThings store `file`, of the service root it records.
    fn recorded(file: StoreFile) -> Result<CursorStore, CursorStoreError> {
        let service_root = recorded_root(&file)?;
        Ok(CursorStore { file, service_root })
    }

    /// Replaces the positions the store holds with what `change` makes of them, in the one write
    /// transaction the store is changed in, which changes nothing when `change` fails.
    fn rewrite(&self, change: impl FnOnce(Positions) -> Result<Positions, CursorStoreError>) -> Result<(), CursorStoreError> {
        self.file.rewrite(|transaction| {
            let mut table = transaction.open_table(POSITIONS).map_err(StoreError::storage(self.cursor()))?;
            let changed = change(read_positions(&table, self.cursor())?)?;
            write_positions(&mut table, changed, self.cursor())
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        cursor_store::CursorStore,
        cursor_store_error::CursorStoreError,
        cursor_update::CursorUpdate,
        positions::Positions,
        reset::{IdText, ResetScope},
        test_stores::create_store,
    };
    use cassiopeia_cursor_store::{
        cursor_kind::{CursorKind, StoreFormat},
        cursor_name::CursorName,
        reset_target::ResetTarget,
        seen_entities::SeenEntities,
    };
    use cassiopeia_sensorthings::{entity_id::EntityId, read_stream::ReadStream, service_root::ServiceRoot, stream_id::StreamId};
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;
    use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
    use std::{collections::BTreeMap, path::Path, time::Duration};
    use tempfile::TempDir;

    const ROOT_A: &str = "https://api-samenmeten.rivm.nl/v1.0";
    const ROOT_B: &str = "https://iot.example.org/v1.1";
    const LOOKBACK: Duration = Duration::from_secs(3600);

    /// The kind of another input's store.
    const OTHER_KIND: CursorKind = CursorKind::new("other", StoreFormat::new(1), "an input of the other kind");

    fn cursor(name: &str) -> CursorName {
        CursorName::try_from(name.to_owned()).unwrap()
    }

    fn root(text: &str) -> ServiceRoot {
        text.parse().unwrap()
    }

    /// The instant `time` on 2026-11-12, in UTC.
    fn at(time: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(&format!("2026-11-12T{time}:00Z")).unwrap().to_utc()
    }

    fn seen(observations: &[(i64, &str)]) -> SeenEntities<EntityId> {
        SeenEntities::from(
            observations
                .iter()
                .map(|(id, time)| (EntityId::Integer(*id), at(time)))
                .collect::<BTreeMap<_, _>>(),
        )
    }

    fn open(folder: &TempDir) -> Result<CursorStore, CursorStoreError> {
        CursorStore::open(folder.path(), cursor("rivm-air"), root(ROOT_A))
    }

    /// The message `outcome` failed with.
    fn refusal<T>(outcome: Result<T, CursorStoreError>) -> String {
        outcome.err().map(|error| error.to_string()).unwrap_or_default()
    }

    /// A store `rivm-air` for root A holding positions for the data streams 5 and 9.
    fn store_with_streams_5_and_9(folder: &TempDir) -> CursorStore {
        let store = open(folder).unwrap();
        let mut update = CursorUpdate::new(at("10:00"), LOOKBACK);
        update.record(ReadStream::Data(StreamId::Datastream(EntityId::Integer(5))), seen(&[(50, "09:30")]));
        update.record(ReadStream::Data(StreamId::Datastream(EntityId::Integer(9))), seen(&[(90, "09:40")]));
        store.commit(update).unwrap();
        store
    }

    #[test]
    fn a_new_store_records_its_kind_format_and_service_root() {
        let folder = tempfile::tempdir().unwrap();
        let nested = folder.path().join("cursors");
        drop(CursorStore::open(&nested, cursor("rivm-air"), root(ROOT_A)).unwrap());

        let database = Database::open(nested.join("rivm-air.redb")).unwrap();
        let transaction = database.begin_read().unwrap();
        let metadata = transaction.open_table(TableDefinition::<&str, &str>::new("metadata")).unwrap();
        let recorded = |key: &str| metadata.get(key).unwrap().unwrap().value().to_owned();

        assert_eq!([recorded("kind"), recorded("format"), recorded("service-root")], ["sensorthings", "1", ROOT_A]);
    }

    #[test]
    fn reopening_for_another_server_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        drop(open(&folder).unwrap());

        assert_eq!(
            refusal(CursorStore::open(folder.path(), cursor("rivm-air"), root(ROOT_B))),
            format!("cursor 'rivm-air' keeps the read positions of '{ROOT_A}', not of '{ROOT_B}': name another cursor for '{ROOT_B}'")
        );
    }

    #[test]
    fn a_second_handle_is_refused_while_one_is_open() {
        let folder = tempfile::tempdir().unwrap();
        let held = open(&folder).unwrap();

        assert_eq!(refusal(open(&folder)), "cursor 'rivm-air' is in use by a running job");
        assert_eq!(
            refusal(CursorStore::open_existing(folder.path(), cursor("rivm-air"))),
            "cursor 'rivm-air' is in use by a running job"
        );
        drop(held);
        assert!(open(&folder).is_ok());
    }

    #[test]
    fn committed_positions_survive_reopening() {
        let folder = tempfile::tempdir().unwrap();
        let store = open(&folder).unwrap();
        let mut update = CursorUpdate::new(at("10:00"), LOOKBACK);
        update.record(ReadStream::Data(StreamId::Datastream(EntityId::Integer(5))), seen(&[(50, "09:30")]));
        update.record(
            ReadStream::Data(StreamId::Datastream(EntityId::Text("t-5".into()))),
            SeenEntities::from(BTreeMap::from([(EntityId::Text("o-1".into()), at("09:45"))])),
        );
        store.commit(update).unwrap();
        let committed = store.positions().unwrap();
        drop(store);

        assert_eq!(committed.len(), 2);
        assert_eq!(open(&folder).unwrap().positions().unwrap(), committed);
    }

    #[test]
    fn an_update_never_committed_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let store = store_with_streams_5_and_9(&folder);
        let committed = store.positions().unwrap();
        let mut update = CursorUpdate::new(at("11:00"), LOOKBACK);
        update.record(ReadStream::Data(StreamId::Datastream(EntityId::Integer(5))), seen(&[(51, "10:30")]));
        drop(update);
        drop(store);

        assert_eq!(open(&folder).unwrap().positions().unwrap(), committed);
    }

    #[test]
    fn commit_prunes_seen_observations_behind_the_lookback() {
        let folder = tempfile::tempdir().unwrap();
        let store = open(&folder).unwrap();
        let mut update = CursorUpdate::new(at("10:00"), LOOKBACK);
        update.record(
            ReadStream::Data(StreamId::Datastream(EntityId::Integer(5))),
            seen(&[(1, "08:30"), (2, "09:10"), (3, "10:00")]),
        );
        store.commit(update).unwrap();
        let positions = store.positions().unwrap();
        let position = positions.get(&ReadStream::Data(StreamId::Datastream(EntityId::Integer(5)))).unwrap();

        assert_eq!(position.high_water(), at("10:00"));
        assert_eq!(position.seen(), &seen(&[(2, "09:10"), (3, "10:00")]));
    }

    #[test]
    fn reset_removes_every_position() {
        let folder = tempfile::tempdir().unwrap();
        let store = store_with_streams_5_and_9(&folder);
        store.reset(&ResetScope::Store, ResetTarget::InitialPoint).unwrap();

        assert_eq!(store.positions().unwrap(), Positions::default());
    }

    #[test]
    fn reset_of_one_stream_keeps_the_others() {
        let folder = tempfile::tempdir().unwrap();
        let store = store_with_streams_5_and_9(&folder);
        let before = store.positions().unwrap();
        store
            .reset(&ResetScope::Datastream(IdText::from(Box::<str>::from("5"))), ResetTarget::InitialPoint)
            .unwrap();
        let after = store.positions().unwrap();

        assert_eq!(after.len(), 1);
        assert_eq!(
            after.get(&ReadStream::Data(StreamId::Datastream(EntityId::Integer(9)))),
            before.get(&ReadStream::Data(StreamId::Datastream(EntityId::Integer(9))))
        );
    }

    #[test]
    fn reset_to_an_instant_sets_high_water_and_clears_seen() {
        let folder = tempfile::tempdir().unwrap();
        let store = store_with_streams_5_and_9(&folder);
        let before = store.positions().unwrap();
        store
            .reset(
                &ResetScope::Datastream(IdText::from(Box::<str>::from("5"))),
                ResetTarget::HighWater(at("08:00")),
            )
            .unwrap();
        let after = store.positions().unwrap();
        let rewound = after.get(&ReadStream::Data(StreamId::Datastream(EntityId::Integer(5)))).unwrap();

        assert_eq!(rewound.high_water(), at("08:00"));
        assert!(rewound.seen().is_empty());
        assert_eq!(
            after.get(&ReadStream::Data(StreamId::Datastream(EntityId::Integer(9)))),
            before.get(&ReadStream::Data(StreamId::Datastream(EntityId::Integer(9))))
        );
    }

    #[test]
    fn reset_to_an_instant_applies_to_every_stream() {
        let folder = tempfile::tempdir().unwrap();
        let store = store_with_streams_5_and_9(&folder);
        store.reset(&ResetScope::Store, ResetTarget::HighWater(at("08:00"))).unwrap();
        let after = store.positions().unwrap();

        for datastream in [5, 9].map(|id| ReadStream::Data(StreamId::Datastream(EntityId::Integer(id)))) {
            let rewound = after.get(&datastream).unwrap();

            assert_eq!((rewound.high_water(), rewound.seen().is_empty()), (at("08:00"), true));
        }
    }

    #[test]
    fn resetting_an_unknown_stream_names_it() {
        let folder = tempfile::tempdir().unwrap();
        let store = store_with_streams_5_and_9(&folder);
        let before = store.positions().unwrap();

        assert_eq!(
            refusal(store.reset(&ResetScope::Datastream(IdText::from(Box::<str>::from("42"))), ResetTarget::InitialPoint)),
            "cursor 'rivm-air' holds no position for the Datastream '42'"
        );
        assert_eq!(
            refusal(store.reset(&ResetScope::MultiDatastream(IdText::from(Box::<str>::from("5"))), ResetTarget::InitialPoint)),
            "cursor 'rivm-air' holds no position for the MultiDatastream '5'"
        );
        assert_eq!(
            refusal(store.reset(&ResetScope::Thing(IdText::from(Box::<str>::from("5"))), ResetTarget::InitialPoint)),
            "cursor 'rivm-air' holds no position for the Thing '5'"
        );
        assert_eq!(store.positions().unwrap(), before);
    }

    #[test]
    fn a_reset_of_a_thing_keeps_the_data_streams_of_its_id() {
        let folder = tempfile::tempdir().unwrap();
        let store = open(&folder).unwrap();
        let mut update = CursorUpdate::new(at("10:00"), LOOKBACK);
        update.record(ReadStream::Data(StreamId::Datastream(EntityId::Integer(12512))), seen(&[(40, "09:30")]));
        update.record(ReadStream::Thing(EntityId::Integer(12512)), seen(&[(88, "09:04")]));
        store.commit(update).unwrap();
        let before = store.positions().unwrap();

        store
            .reset(&ResetScope::Thing(IdText::from(Box::<str>::from("12512"))), ResetTarget::InitialPoint)
            .unwrap();
        let after = store.positions().unwrap();

        assert_eq!(after.len(), 1);
        assert_eq!(
            after.get(&ReadStream::Data(StreamId::Datastream(EntityId::Integer(12512)))),
            before.get(&ReadStream::Data(StreamId::Datastream(EntityId::Integer(12512))))
        );
        assert_eq!(after.get(&ReadStream::Thing(EntityId::Integer(12512))), None);
    }

    #[test]
    fn a_reset_of_a_multi_datastream_keeps_the_datastream_of_its_id() {
        let folder = tempfile::tempdir().unwrap();
        let store = open(&folder).unwrap();
        let mut update = CursorUpdate::new(at("10:00"), LOOKBACK);
        update.record(ReadStream::Data(StreamId::Datastream(EntityId::Integer(4))), seen(&[(40, "09:30")]));
        update.record(ReadStream::Data(StreamId::MultiDatastream(EntityId::Integer(4))), seen(&[(41, "09:40")]));
        store.commit(update).unwrap();
        let before = store.positions().unwrap();

        store
            .reset(&ResetScope::MultiDatastream(IdText::from(Box::<str>::from("4"))), ResetTarget::InitialPoint)
            .unwrap();
        let after = store.positions().unwrap();

        assert_eq!(after.len(), 1);
        assert_eq!(
            after.get(&ReadStream::Data(StreamId::Datastream(EntityId::Integer(4)))),
            before.get(&ReadStream::Data(StreamId::Datastream(EntityId::Integer(4))))
        );
        assert_eq!(after.get(&ReadStream::Data(StreamId::MultiDatastream(EntityId::Integer(4)))), None);
    }

    #[test]
    fn a_store_of_another_kind_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        create_store(folder.path(), "rivm-air", &OTHER_KIND);

        assert_eq!(
            refusal(open(&folder)),
            "cursor 'rivm-air' belongs to an input of kind 'other', not to a SensorThings input"
        );
    }

    #[test]
    fn an_unknown_store_format_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        create_store(
            folder.path(),
            "rivm-air",
            &CursorKind::new("sensorthings", StoreFormat::new(2), "a SensorThings input"),
        );

        assert_eq!(
            refusal(open(&folder)),
            "cursor 'rivm-air' is stored in format 2, and this version of Cassiopeia reads format 1"
        );
    }

    #[test]
    fn a_file_that_is_no_cursor_store_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("rivm-air.redb");
        let database = Database::create(&path).unwrap();
        let transaction = database.begin_write().unwrap();
        transaction
            .open_table(TableDefinition::<&str, u64>::new("other"))
            .unwrap()
            .insert("x", 1)
            .unwrap();
        transaction.commit().unwrap();
        drop(database);

        let expected = format!("cursor 'rivm-air' cannot be opened: '{}' is no cursor store", path.display());
        assert_eq!(refusal(open(&folder)), expected);
        assert_eq!(refusal(CursorStore::open_existing(folder.path(), cursor("rivm-air"))), expected);
    }

    #[test]
    fn an_absent_cursor_is_not_found() {
        let folder = tempfile::tempdir().unwrap();

        assert_eq!(
            refusal(CursorStore::open_existing(folder.path(), cursor("nope"))),
            format!("cursor 'nope' does not exist in '{}'", folder.path().display())
        );
        assert!(!folder.path().join("nope.redb").exists());
    }

    #[test]
    fn an_existing_cursor_reads_its_service_root() {
        let folder = tempfile::tempdir().unwrap();
        drop(open(&folder).unwrap());
        let store = CursorStore::open_existing(folder.path(), cursor("rivm-air")).unwrap();

        assert_eq!(store.service_root(), &root(ROOT_A));
        assert_eq!(store.cursor(), &cursor("rivm-air"));
        assert_eq!(store.path(), folder.path().join("rivm-air.redb"));
    }

    /// The names of the stores `folder` lists, or the message the first refused store failed with.
    fn listed(folder: &Path) -> Result<Vec<String>, String> {
        CursorStore::list(folder)
            .map_err(|refusal| refusal.to_string())?
            .map(|store| store.map(|store| store.cursor().to_string()).map_err(|refusal| refusal.to_string()))
            .collect()
    }

    #[test]
    fn stores_are_listed_by_name_and_one_of_another_kind_is_left_out() {
        let folder = TempDir::new().unwrap();
        for name in ["b", "a"] {
            drop(CursorStore::open(folder.path(), cursor(name), root(ROOT_A)).unwrap());
        }
        create_store(folder.path(), "other-kind", &OTHER_KIND);

        assert_eq!(listed(folder.path()), Ok(vec!["a".to_owned(), "b".to_owned()]));
    }

    #[test]
    fn a_store_in_use_is_refused_as_opening_it_is() {
        let folder = TempDir::new().unwrap();
        let held = CursorStore::open(folder.path(), cursor("a"), root(ROOT_A)).unwrap();

        assert_eq!(listed(folder.path()), Err("cursor 'a' is in use by a running job".to_owned()));
        drop(held);
    }
}
