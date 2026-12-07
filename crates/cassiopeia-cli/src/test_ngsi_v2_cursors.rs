//! What the NGSI-v2 cursor commands' tests share: NGSI-v2 cursor stores of one broker in a temporary
//! cursors folder, moved by the cycles a run would commit.

use crate::test_cursors::cursor;
use cassiopeia_cursor_store::seen_entities::SeenEntities;
use cassiopeia_ngsi_v2::{api_root::ApiRoot, entity::entity_key::EntityKey, selection::canonical_selection::CanonicalSelection, tenancy::tenant::Tenant};
use cassiopeia_ngsi_v2_cursor::{
    cursor_store::NgsiV2CursorStore,
    cursor_update::{CursorUpdate, PositionChange},
};
use cassiopeia_time_point::lookback::Lookback;
use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};
use std::{path::Path, time::Duration};
use url::Url;

/// The API root of the broker every store of the tests was read from.
pub(crate) const ORION: &str = "https://orion.example.org/v2";

/// The selection every cycle of the tests read, `types: ["Device"]`, as a store records it.
pub(crate) const DEVICES: &str = r#"{"types":["Device"]}"#;

/// The instant the RFC 3339 text `text` names.
pub(crate) fn instant(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text).unwrap().to_utc()
}

/// Opens the NGSI-v2 store `name` of `folder` for the tenant `tenant`, or the default tenant when
/// none is given, of the broker at [`ORION`], creating it when there is none.
pub(crate) fn open_ngsi_v2(folder: &Path, name: &str, tenant: Option<&str>) -> NgsiV2CursorStore {
    let root = ApiRoot::try_from(Url::parse(ORION).unwrap()).unwrap();
    let tenant = tenant.map(|tenant| Tenant::try_from(tenant.to_owned()).unwrap());
    NgsiV2CursorStore::open(folder, cursor(name), root, tenant).unwrap()
}

/// Commits to `store` the cycle that read [`DEVICES`] with a lookback of one minute and wrote the
/// Devices of `written`, each by id with the RFC 3339 instant it was modified at.
pub(crate) fn commit_ngsi_v2_cycle(store: &NgsiV2CursorStore, written: &[(&str, &str)]) {
    let mut seen = SeenEntities::default();
    for (id, modified) in written {
        let entity: Map<String, Value> = serde_json::from_value(json!({"id": id, "type": "Device"})).unwrap();
        seen.insert(EntityKey::of(&entity).unwrap(), instant(modified));
    }
    let lookback = Lookback::try_from(Duration::from_mins(1)).unwrap();
    let selection = CanonicalSelection::from(Box::<str>::from(DEVICES));
    store.commit(CursorUpdate::new(selection, lookback, seen, PositionChange::Advance)).unwrap();
}
