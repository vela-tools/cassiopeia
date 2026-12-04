use crate::{
    error::Result,
    input_config::{InputConfig, LaneSource},
    kind_stores::{KindCursors, KindStores},
};
use cassiopeia_ngsi_v2_cursor::cursor_store::NgsiV2CursorStore;
use cassiopeia_sensorthings_cursor::cursor_store::CursorStore;
use std::path::Path;

/// The cursor stores of a run's incremental inputs: one table for each kind of input, holding its
/// stores by cursor name.
///
/// Every store is opened when the run is built and held until the run ends, scheduled cycles
/// included, so another run of the same manifest, or a cursor reset, is refused meanwhile. A store
/// that cannot be opened fails the run before it sends any request.
#[derive(Debug, Default)]
pub(crate) struct CursorStores {
    /// The stores of the inputs that read a SensorThings server incrementally.
    sensorthings: KindStores<CursorStore>,
    /// The stores of the inputs that read an NGSI-v2 broker incrementally.
    ngsi_v2: KindStores<NgsiV2CursorStore>,
}

/// The cursors one cycle reads through, one table for each kind of input.
#[derive(Debug)]
pub(crate) struct CycleCursors {
    /// The cursors of the inputs that read a SensorThings server incrementally.
    pub(crate) sensorthings: KindCursors<CursorStore>,
    /// The cursors of the inputs that read an NGSI-v2 broker incrementally.
    pub(crate) ngsi_v2: KindCursors<NgsiV2CursorStore>,
}

impl CursorStores {
    /// Opens, in `folder`, the store of every input among `inputs` that reads incrementally, in the
    /// order of `inputs`, each as its kind of input opens one.
    ///
    /// # Errors
    ///
    /// Returns [`PipelineError::Cursor`](crate::error::PipelineError::Cursor) or
    /// [`PipelineError::NgsiV2Cursor`](crate::error::PipelineError::NgsiV2Cursor) for the first store
    /// that cannot be opened, as when another run holds it or it keeps the positions of another server
    /// or broker.
    pub(crate) fn open(inputs: &[InputConfig], folder: &Path) -> Result<CursorStores> {
        let mut stores = CursorStores::default();
        for input in inputs {
            match &input.source {
                LaneSource::Files(_) => {}
                LaneSource::SensorThings(service) => stores.sensorthings.open(folder, service)?,
                LaneSource::NgsiV2 { broker, .. } => stores.ngsi_v2.open(folder, broker)?,
            }
        }
        Ok(stores)
    }

    /// The cursors of the cycle about to start, each holding the position its store holds now.
    ///
    /// # Errors
    ///
    /// Returns [`PipelineError::Cursor`](crate::error::PipelineError::Cursor) or
    /// [`PipelineError::NgsiV2Cursor`](crate::error::PipelineError::NgsiV2Cursor) when a store's
    /// position cannot be read.
    pub(crate) fn start_cycle(&self) -> Result<CycleCursors> {
        Ok(CycleCursors {
            sensorthings: self.sensorthings.start_cycle()?,
            ngsi_v2: self.ngsi_v2.start_cycle()?,
        })
    }

    /// Commits the update every read of `cycle` left, each store in one write transaction, one kind
    /// of input after another, SensorThings first, and the stores of one kind in cursor-name order.
    ///
    /// A cursor whose read left no update stays where it was.
    ///
    /// # Errors
    ///
    /// Returns [`PipelineError::Cursor`](crate::error::PipelineError::Cursor) or
    /// [`PipelineError::NgsiV2Cursor`](crate::error::PipelineError::NgsiV2Cursor) for the first store
    /// whose commit fails; the stores before it stay committed.
    pub(crate) fn commit(&self, cycle: CycleCursors) -> Result<()> {
        // Taken apart whole, so a table of another kind cannot be added without being committed.
        let CycleCursors { sensorthings, ngsi_v2 } = cycle;
        self.sensorthings.commit(sensorthings)?;
        self.ngsi_v2.commit(ngsi_v2)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        cursor_stores::CursorStores,
        error::PipelineError,
        input_config::{InputConfig, build_input_config},
    };
    use cassiopeia_cursor_store::{cursor_name::CursorName, seen_entities::SeenEntities, store_error::StoreError};
    use cassiopeia_manifest::input::ManifestInput;
    use cassiopeia_sensorthings::{entity_id::EntityId, read_stream::ReadStream, service_root::ServiceRoot, stream_id::StreamId};
    use cassiopeia_sensorthings_cursor::{cursor_store::CursorStore, cursor_store_error::CursorStoreError, cursor_update::CursorUpdate};
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::Map;
    use std::{collections::BTreeMap, time::Duration};
    use tempfile::TempDir;
    use url::Url;

    /// The lane of an input that reads `root` incrementally through the cursor `cursor`.
    fn incremental(root: &str, cursor: &str) -> InputConfig {
        let json = format!(
            r#"{{"source": "{root}", "format": "sensorthings", "mapping": "m.json5", "sensorthings": {{"read": {{"incremental": {{"cursor": "{cursor}"}}}}}}}}"#
        );
        build_input_config(&serde_json::from_str::<ManifestInput>(&json).unwrap(), &Map::new()).unwrap()
    }

    /// The lane of an input that reads the latest readings of `root`.
    fn latest(root: &str) -> InputConfig {
        let json = format!(r#"{{"source": "{root}", "format": "sensorthings", "mapping": "m.json5"}}"#);
        build_input_config(&serde_json::from_str::<ManifestInput>(&json).unwrap(), &Map::new()).unwrap()
    }

    fn name(cursor: &str) -> CursorName {
        CursorName::try_from(cursor.to_owned()).unwrap()
    }

    fn root(url: &str) -> ServiceRoot {
        ServiceRoot::try_from(Url::parse(url).unwrap()).unwrap()
    }

    /// The update of a cycle that wrote the Observation 1 of data stream 5 at `time`.
    fn update(time: DateTime<Utc>) -> CursorUpdate {
        let mut update = CursorUpdate::new(time, Duration::from_secs(3600));
        update.record(
            ReadStream::Data(StreamId::Datastream(EntityId::Integer(5))),
            SeenEntities::from(BTreeMap::from([(EntityId::Integer(1), time)])),
        );
        update
    }

    #[test]
    fn only_incremental_inputs_open_a_store_and_hold_it() {
        let folder = TempDir::new().unwrap();
        let inputs = [incremental("https://a.example/v1.1", "air"), latest("https://b.example/v1.1")];

        let stores = CursorStores::open(&inputs, folder.path()).unwrap();

        assert!(folder.path().join("air.redb").exists());
        assert_eq!(folder.path().read_dir().unwrap().count(), 1);
        let held = CursorStore::open(folder.path(), name("air"), root("https://a.example/v1.1")).unwrap_err();
        assert!(matches!(held, CursorStoreError::Store(StoreError::InUse { .. })), "{held:?}");
        drop(stores);
        CursorStore::open(folder.path(), name("air"), root("https://a.example/v1.1")).unwrap();
    }

    #[test]
    fn a_store_of_another_server_fails_the_run() {
        let folder = TempDir::new().unwrap();
        drop(CursorStore::open(folder.path(), name("air"), root("https://other.example/v1.1")).unwrap());

        let error = CursorStores::open(&[incremental("https://a.example/v1.1", "air")], folder.path()).unwrap_err();

        assert!(matches!(&error, PipelineError::Cursor(CursorStoreError::OtherServiceRoot { .. })), "{error:?}");
    }

    #[test]
    fn a_claimed_cursor_s_update_is_committed_and_an_unclaimed_one_changes_nothing() {
        let folder = TempDir::new().unwrap();
        let inputs = [incremental("https://a.example/v1.1", "air"), incremental("https://a.example/v1.1", "noise")];
        let stores = CursorStores::open(&inputs, folder.path()).unwrap();
        let time = DateTime::parse_from_rfc3339("2026-11-12T10:00:00Z").unwrap().to_utc();

        let mut cycle = stores.start_cycle().unwrap();
        let claimed = cycle.sensorthings.claim(&name("air")).unwrap();
        assert!(cycle.sensorthings.claim(&name("air")).is_none());
        let (positions, slot) = claimed.into_parts();
        assert!(positions.is_empty());
        slot.fill(update(time));
        stores.commit(cycle).unwrap();

        let mut next = stores.start_cycle().unwrap();
        let (air, _) = next.sensorthings.claim(&name("air")).unwrap().into_parts();
        let (noise, _) = next.sensorthings.claim(&name("noise")).unwrap().into_parts();
        assert_eq!(
            air.get(&ReadStream::Data(StreamId::Datastream(EntityId::Integer(5)))).unwrap().high_water(),
            time
        );
        assert!(noise.is_empty());
    }
}
