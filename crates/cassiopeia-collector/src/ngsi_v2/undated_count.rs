use crate::ngsi_v2::entities_undated::EntitiesUndated;
use cassiopeia_ngsi_v2::{api_root::ApiRoot, entity::entity_key::EntityKey, paging::entity_page::PageEntity, request::seek_key::SeekKey};
use std::num::NonZeroU64;

/// The entities a read of a broker writes without a known time under the key it seeks by: how many,
/// each counted once when it is written, and the first of them that has a key.
#[derive(Debug, Default)]
pub(crate) struct UndatedCount {
    /// How many entities were written without a known time under the read's key.
    count: u64,
    /// The first of them that has a key.
    first: Option<EntityKey>,
}

impl UndatedCount {
    /// Counts `entity`, as it is written, when its time under the read's key is not known.
    pub(crate) fn written(&mut self, entity: &PageEntity) {
        if entity.seek_time().is_some() {
            return;
        }
        self.count += 1;
        if self.first.is_none() {
            // The finding names the entity, while the entity is written as served.
            self.first = entity.key().cloned();
        }
    }

    /// The finding of the read of `root`, which sought by `key`, that wrote the entities counted, if
    /// it wrote any.
    pub(crate) fn into_finding(self, root: &ApiRoot, key: SeekKey) -> Option<EntitiesUndated> {
        // The finding names the root, while the read keeps its own.
        NonZeroU64::new(self.count).map(|count| EntitiesUndated::new(root.clone(), key, self.first, count))
    }
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::{test_collection::page_entity, undated_count::UndatedCount};
    use cassiopeia_ngsi_v2::{api_root::ApiRoot, paging::entity_page::PageEntity, request::seek_key::SeekKey};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use url::Url;

    fn root() -> ApiRoot {
        ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap()
    }

    fn dated(id: &str) -> PageEntity {
        page_entity(json!({"id": id, "type": "T", "dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z", "metadata": {}}}))
    }

    fn undated(id: &str) -> PageEntity {
        page_entity(json!({"id": id, "type": "T"}))
    }

    #[test]
    fn a_read_of_dated_entities_finds_nothing() {
        let mut count = UndatedCount::default();
        count.written(&dated("a"));

        assert_eq!(count.into_finding(&root(), SeekKey::DateCreated), None);
    }

    #[test]
    fn undated_entities_are_counted_naming_the_first_with_a_key() {
        let mut count = UndatedCount::default();
        for served in [dated("a"), page_entity(json!({"id": 5, "type": "T"})), undated("b"), undated("c")] {
            count.written(&served);
        }

        let undated = count.into_finding(&root(), SeekKey::DateCreated).unwrap();

        assert_eq!(undated.count().get(), 3);
        assert_eq!(undated.key(), SeekKey::DateCreated);
        assert_eq!(undated.first().map(|key| key.id().to_string()), Some("b".to_owned()));
    }
}
