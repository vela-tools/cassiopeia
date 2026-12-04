use cassiopeia_cursor_store::seen_entities::SeenEntities;
use cassiopeia_ngsi_v2::{entity::entity_key::EntityKey, paging::entity_page::PageEntity};

/// What a read of a broker keeps of the position it resumes and the one it reaches, entity by
/// entity, beside writing them.
pub(crate) trait PositionRecord {
    /// Whether the position the read resumes has seen `entity` unchanged, so the read drops it.
    fn has_seen(&self, entity: &PageEntity) -> bool;

    /// Records that the read wrote `entity`.
    fn record(&mut self, entity: &PageEntity);
}

/// The record of a current read: it resumes no position and reaches none, so it drops nothing and
/// records nothing.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NoPosition;

impl PositionRecord for NoPosition {
    fn has_seen(&self, _entity: &PageEntity) -> bool {
        false
    }

    fn record(&mut self, _entity: &PageEntity) {}
}

/// The record of an incremental read: it drops an entity whose key and modification time are among
/// the entities the position it resumes has seen, and records every entity it writes with a key and a
/// known modification time.
///
/// An entity without either cannot be compared with what was seen, so it is written, and changes
/// nothing in the position.
#[derive(Debug)]
pub(crate) struct ResumedPosition<'position> {
    /// The entities the position the read resumes has seen; none when it resumes no position.
    seen: Option<&'position SeenEntities<EntityKey>>,
    /// The entities the read wrote with a key and a known modification time, each with that time.
    written: SeenEntities<EntityKey>,
}

impl<'position> ResumedPosition<'position> {
    /// The record of a read that resumes a position that has seen `seen`, or none.
    pub(crate) fn new(seen: Option<&'position SeenEntities<EntityKey>>) -> ResumedPosition<'position> {
        ResumedPosition {
            seen,
            written: SeenEntities::default(),
        }
    }

    /// Consumes the record and returns the entities the read wrote with a key and a known
    /// modification time.
    pub(crate) fn into_written(self) -> SeenEntities<EntityKey> {
        self.written
    }
}

impl PositionRecord for ResumedPosition<'_> {
    fn has_seen(&self, entity: &PageEntity) -> bool {
        self.seen
            .zip(entity.key())
            .zip(entity.seek_time())
            .is_some_and(|((seen, key), time)| seen.has_seen(key, time.instant()))
    }

    fn record(&mut self, entity: &PageEntity) {
        if let (Some(key), Some(time)) = (entity.key(), entity.seek_time()) {
            // The position keeps the key, while the entity is written as served.
            self.written.insert(key.clone(), time.instant());
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::{
        position_record::{NoPosition, PositionRecord, ResumedPosition},
        test_collection::keyed_page_entity,
    };
    use cassiopeia_cursor_store::seen_entities::SeenEntities;
    use cassiopeia_ngsi_v2::{entity::entity_key::EntityKey, paging::entity_page::PageEntity, request::seek_key::SeekKey};
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    fn instant(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().to_utc()
    }

    /// The entity `id` of the type `Device`, served to an incremental read with a `dateModified` of
    /// `modified` that carries `metadata`.
    fn served(id: &str, modified: &str, metadata: &Value) -> PageEntity {
        keyed_page_entity(
            json!({"id": id, "type": "Device", "dateModified": {"type": "DateTime", "value": modified, "metadata": metadata}}),
            SeekKey::DateModified,
        )
    }

    /// The entity `id` of the type `Device`, last modified at `modified`.
    fn entity(id: &str, modified: &str) -> PageEntity {
        served(id, modified, &json!({}))
    }

    /// The entity `id` of the type `Device`, served with a user's attribute `dateModified` of
    /// `modified` in the builtin's place.
    fn with_users_date_modified(id: &str, modified: &str) -> PageEntity {
        served(id, modified, &json!({"dateModified": {"type": "DateTime", "value": modified}}))
    }

    fn key(entity: &PageEntity) -> EntityKey {
        entity.key().unwrap().clone()
    }

    #[test]
    fn a_current_read_drops_nothing_and_records_nothing() {
        let mut record = NoPosition;
        record.record(&entity("E1", "2026-12-02T09:59:41.512Z"));

        assert!(!record.has_seen(&entity("E1", "2026-12-02T09:59:41.512Z")));
    }

    #[test]
    fn an_entity_seen_at_the_same_instant_is_dropped_whatever_its_text() {
        let mut seen = SeenEntities::default();
        seen.insert(key(&entity("E2", "2026-12-02T09:58:10.004Z")), instant("2026-12-02T09:58:10.004Z"));
        let record = ResumedPosition::new(Some(&seen));

        assert!(record.has_seen(&entity("E2", "2026-12-02T09:58:10.0040Z")));
        assert!(!record.has_seen(&entity("E2", "2026-12-02T09:58:50.000Z")));
        assert!(!record.has_seen(&entity("E1", "2026-12-02T09:58:10.004Z")));
        assert!(!ResumedPosition::new(None).has_seen(&entity("E2", "2026-12-02T09:58:10.004Z")));
    }

    #[test]
    fn only_an_entity_with_a_known_modification_time_is_recorded() {
        let mut record = ResumedPosition::new(None);
        record.record(&entity("E1", "2026-12-02T09:59:41.512Z"));
        record.record(&with_users_date_modified("E2", "2026-12-02T09:58:10.004Z"));

        let mut expected = SeenEntities::default();
        expected.insert(key(&entity("E1", "2026-12-02T09:59:41.512Z")), instant("2026-12-02T09:59:41.512Z"));
        assert_eq!(record.into_written(), expected);
    }
}
