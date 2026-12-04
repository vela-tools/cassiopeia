use crate::{
    error::Result,
    held_store::HeldStore,
    kind_stores::{KindCursors, KindStores},
};
use cassiopeia_collector::cursor_cycle::CursorCycle;
use cassiopeia_ngsi_v2::broker::NgsiV2Broker;
use cassiopeia_ngsi_v2_cursor::{committed_cursor::CommittedCursor, cursor_store::NgsiV2CursorStore, cursor_update::CursorUpdate};
use std::path::Path;

impl HeldStore for NgsiV2CursorStore {
    type Position = CommittedCursor;
    type Update = CursorUpdate;

    fn committed(&self) -> Result<CommittedCursor> {
        Ok(NgsiV2CursorStore::committed(self)?)
    }

    fn commit(&self, update: CursorUpdate) -> Result<()> {
        Ok(NgsiV2CursorStore::commit(self, update)?)
    }
}

impl KindStores<NgsiV2CursorStore> {
    /// Opens, in `folder`, the store of the cursor `broker` is read incrementally through, for the
    /// broker's API root and the tenant its settings read, and holds it until the run ends. A broker
    /// read otherwise has no store.
    ///
    /// # Errors
    ///
    /// Returns [`PipelineError::NgsiV2Cursor`](crate::error::PipelineError::NgsiV2Cursor) when the
    /// store cannot be opened, as when another run holds it or it keeps the position of another
    /// broker or tenant.
    pub(crate) fn open(&mut self, folder: &Path, broker: &NgsiV2Broker) -> Result<()> {
        if let Some(cursor) = broker.settings().read().cursor() {
            // The store and the table each own the name, and the store the root and the tenant, while
            // the lane keeps its own.
            let store = NgsiV2CursorStore::open(folder, cursor.clone(), broker.root().clone(), broker.settings().tenant().cloned())?;
            self.hold(cursor.clone(), store);
        }
        Ok(())
    }
}

impl KindCursors<NgsiV2CursorStore> {
    /// The cursor `broker` is read incrementally through, for the lane that reads it this cycle: the
    /// position to resume from, with the selection it was read with, and the slot to leave its update
    /// in. `None` when `broker` is read otherwise, or when its cursor was claimed already.
    pub(crate) fn claim_for(&mut self, broker: &NgsiV2Broker) -> Option<CursorCycle<CommittedCursor, CursorUpdate>> {
        self.claim(broker.settings().read().cursor()?)
    }
}

#[cfg(test)]
mod tests {
    use crate::kind_stores::KindStores;
    use cassiopeia_ngsi_v2::{api_root::ApiRoot, broker::NgsiV2Broker};
    use cassiopeia_ngsi_v2_cursor::{committed_cursor::CommittedCursor, cursor_store::NgsiV2CursorStore};
    use pretty_assertions::assert_eq;
    use tempfile::TempDir;
    use url::Url;

    /// The broker `https://a.example/v2`, read with the settings `settings`.
    fn broker(settings: &str) -> NgsiV2Broker {
        let root = ApiRoot::try_from(Url::parse("https://a.example/v2").unwrap()).unwrap();
        NgsiV2Broker::new(root, serde_json::from_str(settings).unwrap())
    }

    #[test]
    fn a_current_read_opens_no_store() {
        let folder = TempDir::new().unwrap();
        let mut stores = KindStores::<NgsiV2CursorStore>::default();

        stores.open(folder.path(), &broker("{}")).unwrap();

        assert_eq!(folder.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn only_the_lane_of_an_incremental_read_claims_its_cursor_and_only_once() {
        let folder = TempDir::new().unwrap();
        let incremental = broker(r#"{"tenant": "smartcity", "read": {"incremental": {"cursor": "madrid-air"}}}"#);
        let current = broker("{}");
        let mut stores = KindStores::<NgsiV2CursorStore>::default();
        stores.open(folder.path(), &incremental).unwrap();
        stores.open(folder.path(), &current).unwrap();

        let mut cursors = stores.start_cycle().unwrap();

        let (committed, _) = cursors.claim_for(&incremental).unwrap().into_parts();
        assert_eq!(committed, CommittedCursor::default());
        assert!(cursors.claim_for(&incremental).is_none());
        assert!(cursors.claim_for(&current).is_none());
    }
}
