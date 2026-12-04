//! What the cursor store's tests share: instants, entity keys and the entities a position has seen,
//! and stores that are no NGSI-v2 store of format 1, as another kind of input or another format
//! records itself.

use cassiopeia_cursor_store::{cursor_kind::CursorKind, seen_entities::SeenEntities, store_file::StoreFile};
use cassiopeia_ngsi_v2::entity::entity_key::EntityKey;
use cassiopeia_time_point::lookback::Lookback;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

/// The instant `time` on 2026-12-02, in UTC, such as `09:58:10.004`.
pub(crate) fn at(time: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&format!("2026-12-02T{time}Z")).unwrap().to_utc()
}

/// A lookback of one minute, the default.
pub(crate) fn minute() -> Lookback {
    Lookback::try_from(Duration::from_mins(1)).unwrap()
}

/// The key of the entity `id` of the type `Device`, in `path` when one is given.
pub(crate) fn key(id: &str, path: Option<&str>) -> EntityKey {
    let mut served = json!({"id": id, "type": "Device"});
    if let Some(path) = path {
        served["servicePath"] = json!({"type": "Text", "value": path, "metadata": {}});
    }
    let Value::Object(served) = served else {
        panic!("expected an object");
    };
    EntityKey::of(&served).unwrap()
}

/// The entities of the type `Device` with the ids given, each seen at the time given for it.
pub(crate) fn seen(entities: &[(&str, &str)]) -> SeenEntities<EntityKey> {
    let mut seen = SeenEntities::default();
    for (id, time) in entities {
        seen.insert(key(id, None), at(time));
    }
    seen
}

/// Creates the store `name` in `folder` as a store of `kind`, recording nothing but its kind and
/// format.
pub(crate) fn create_store(folder: &Path, name: &str, kind: &CursorKind) {
    drop(StoreFile::open(folder, name.parse().unwrap(), kind, |_| Ok(())).unwrap());
}
