use crate::{error::Result, held_store::HeldStore, kind_stores::KindStores};
use cassiopeia_sensorthings::service::SensorThingsService;
use cassiopeia_sensorthings_cursor::{cursor_store::CursorStore, cursor_update::CursorUpdate, positions::Positions};
use std::path::Path;

impl HeldStore for CursorStore {
    type Position = Positions;
    type Update = CursorUpdate;

    fn committed(&self) -> Result<Positions> {
        Ok(self.positions()?)
    }

    fn commit(&self, update: CursorUpdate) -> Result<()> {
        Ok(CursorStore::commit(self, update)?)
    }
}

impl KindStores<CursorStore> {
    /// Opens, in `folder`, the store of the cursor `service` is read incrementally through, for the
    /// server it reads, and holds it until the run ends. A server read otherwise has no store.
    ///
    /// # Errors
    ///
    /// Returns [`PipelineError::Cursor`](crate::error::PipelineError::Cursor) when the store cannot
    /// be opened, as when another run holds it or it keeps the positions of another server.
    pub(crate) fn open(&mut self, folder: &Path, service: &SensorThingsService) -> Result<()> {
        if let Some(cursor) = service.settings().read().cursor() {
            // The store and the table each own the name, and the store the root, while the lane keeps
            // its own.
            let store = CursorStore::open(folder, cursor.clone(), service.root().clone())?;
            self.hold(cursor.clone(), store);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::kind_stores::KindStores;
    use cassiopeia_sensorthings::{service::SensorThingsService, service_root::ServiceRoot};
    use cassiopeia_sensorthings_cursor::cursor_store::CursorStore;
    use pretty_assertions::assert_eq;
    use tempfile::TempDir;
    use url::Url;

    #[test]
    fn a_server_read_other_than_incrementally_opens_no_store() {
        let folder = TempDir::new().unwrap();
        let mut stores = KindStores::<CursorStore>::default();

        for read in [r#""latest""#, r#"{"range": {"last": "24h"}}"#] {
            let root = ServiceRoot::try_from(Url::parse("https://a.example/v1.1").unwrap()).unwrap();
            let service = SensorThingsService::new(root, serde_json::from_str(&format!(r#"{{"read": {read}}}"#)).unwrap());
            stores.open(folder.path(), &service).unwrap();
        }

        assert_eq!(folder.path().read_dir().unwrap().count(), 0);
    }
}
