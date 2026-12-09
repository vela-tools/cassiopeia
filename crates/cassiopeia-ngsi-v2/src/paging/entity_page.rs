use crate::{
    entity::{
        broker_instant::BrokerInstant,
        entity_key::{EntityKey, PathAbsence},
    },
    json_array::json_array,
    json_kind::JsonKind,
    request::seek_key::SeekKey,
};
use serde_json::{Map, Value};
use thiserror::Error;

/// One entity of a page, as the broker served it, with what a read pages by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageEntity {
    /// What identifies the entity, when its `id` and its `type` are text.
    key: Option<EntityKey>,
    /// The entity's time under the key the read orders and seeks by, when the broker served it.
    seek_time: Option<BrokerInstant>,
    /// The entity's JSON as the broker served it.
    served: Map<String, Value>,
}

/// One page a broker answered a read with: its entities, in the order served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityPage(Vec<PageEntity>);

/// Why a body is no page of entities.
#[derive(Debug, Error)]
pub enum PageDefect {
    /// The body is no JSON, with the parser's reason in the message, as `json_array` says.
    #[error("the page is no JSON: {reason}")]
    NotJson {
        /// Why the body is no JSON.
        reason: serde_json::Error,
    },

    /// The body is JSON, but no array.
    #[error("the page is a JSON {found}, not an array of entities")]
    NotAnArray {
        /// What the body is.
        found: JsonKind,
    },

    /// An item of the array is no object.
    #[error("item {position} of the page is a JSON {found}, not an object")]
    ItemNotAnObject {
        /// The item's place in the page, counted from 1.
        position: usize,
        /// What the item is.
        found: JsonKind,
    },
}

impl PageEntity {
    /// The entity a broker served as `served`, to a read that orders and seeks by `key`.
    ///
    /// Its time under the key is known when the broker served the builtin attribute of the key and
    /// its value reads as an instant. A member of that name with metadata is a user's attribute,
    /// which the broker serves in the builtin's place while it still orders and filters by the
    /// builtin, so its value says nothing about where the entity sits in a read.
    #[must_use]
    pub fn new(served: Map<String, Value>, key: SeekKey) -> PageEntity {
        let seek_time = key.builtin().served_text(&served).and_then(|text| BrokerInstant::try_from(text).ok());
        PageEntity {
            key: EntityKey::of(&served),
            seek_time,
            served,
        }
    }

    /// What identifies the entity, when its `id` and its `type` are text.
    #[must_use]
    pub const fn key(&self) -> Option<&EntityKey> {
        self.key.as_ref()
    }

    /// Why the entity's key holds no service path, when it has a key without one.
    #[must_use]
    pub fn path_absence(&self) -> Option<PathAbsence<'_>> {
        self.key.as_ref().and_then(|key| PathAbsence::of(key, &self.served))
    }

    /// The entity's time under the key the read orders and seeks by, when the broker served it: when
    /// it was created, for a current read, or last modified, for an incremental read.
    #[must_use]
    pub const fn seek_time(&self) -> Option<&BrokerInstant> {
        self.seek_time.as_ref()
    }

    /// Consumes the entity and returns its JSON as the broker served it.
    #[must_use]
    pub fn into_served(self) -> Map<String, Value> {
        self.served
    }
}

impl EntityPage {
    /// Reads a page from the body a broker answered a read that orders and seeks by `key` with: a JSON
    /// array of entities, each an object.
    ///
    /// A member an entity names twice reads as its later value, which for a broker that serves a
    /// builtin after a user's attribute of the same name is the builtin.
    ///
    /// # Errors
    ///
    /// Returns [`PageDefect::NotJson`] for a body that is no JSON, [`PageDefect::NotAnArray`] for one
    /// that is no array, and [`PageDefect::ItemNotAnObject`] for an array with an item that is no
    /// object.
    pub fn from_body(body: &[u8], key: SeekKey) -> Result<EntityPage, PageDefect> {
        json_array(body, |reason| PageDefect::NotJson { reason }, |found| PageDefect::NotAnArray { found })?
            .into_iter()
            .enumerate()
            .map(|(index, item)| match item {
                Value::Object(served) => Ok(PageEntity::new(served, key)),
                other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_)) => Err(PageDefect::ItemNotAnObject {
                    position: index + 1,
                    found: JsonKind::from(&other),
                }),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(EntityPage)
    }

    /// The page's entities, in the order served.
    #[must_use]
    pub fn entities(&self) -> &[PageEntity] {
        &self.0
    }

    /// Consumes the page and returns its entities, in the order served.
    #[must_use]
    pub fn into_entities(self) -> Vec<PageEntity> {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        entity::broker_instant::BrokerInstant,
        json_kind::JsonKind,
        paging::entity_page::{EntityPage, PageDefect, PageEntity},
        request::seek_key::SeekKey,
    };
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};

    /// The entity a broker served as `value` to a read that orders and seeks by `key`.
    fn keyed(value: Value, key: SeekKey) -> PageEntity {
        let Value::Object(served) = value else {
            panic!("expected an object");
        };
        PageEntity::new(served, key)
    }

    /// The entity a broker served as `value` to a current read.
    fn entity(value: Value) -> PageEntity {
        keyed(value, SeekKey::DateCreated)
    }

    /// The page a broker answered a current read with as `body`.
    fn page(body: &[u8]) -> Result<EntityPage, PageDefect> {
        EntityPage::from_body(body, SeekKey::DateCreated)
    }

    fn ids(page: &EntityPage) -> Vec<String> {
        page.entities().iter().filter_map(PageEntity::key).map(|key| key.id().to_string()).collect()
    }

    #[test]
    fn an_array_of_objects_is_a_page_of_entities_in_the_order_served() {
        let served_page = page(br#"[{"id":"a","type":"T"},{"id":"b","type":"T"}]"#).unwrap();

        assert_eq!(ids(&served_page), ["a", "b"]);
        assert_eq!(page(b"[]").unwrap().entities(), []);
    }

    #[test]
    fn a_body_that_is_no_array_of_objects_is_refused_for_what_it_is() {
        assert!(matches!(page(br#"{"error":"x"}"#), Err(PageDefect::NotAnArray { found: JsonKind::Object })));
        assert!(matches!(
            page(b"[1]"),
            Err(PageDefect::ItemNotAnObject {
                position: 1,
                found: JsonKind::Number
            })
        ));
        assert!(matches!(page(b"not json"), Err(PageDefect::NotJson { .. })));
    }

    #[test]
    fn a_defect_says_what_was_found() {
        assert_eq!(
            page(b"<html></html>").unwrap_err().to_string(),
            "the page is no JSON: expected value at line 1 column 1"
        );
        assert_eq!(
            page(br#"[{"id":"a","type":"T"},"b"]"#).unwrap_err().to_string(),
            "item 2 of the page is a JSON string, not an object"
        );
        assert_eq!(
            page(br#"{"error":"x"}"#).unwrap_err().to_string(),
            "the page is a JSON object, not an array of entities"
        );
    }

    #[test]
    fn a_builtin_creation_time_is_known_as_its_instant_with_its_text() {
        let served = entity(json!({"id": "a", "type": "T", "dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z", "metadata": {}}}));

        let created = served.seek_time().unwrap();
        assert_eq!(created.instant(), Utc.with_ymd_and_hms(2026, 11, 2, 8, 0, 0).unwrap());
        assert_eq!(created.text(), "2026-11-02T08:00:00.000Z");
    }

    #[test]
    fn a_creation_time_with_metadata_missing_or_unreadable_is_unknown() {
        let cases = [
            json!({"id": "a", "type": "T", "dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z", "metadata": {
                "dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z"},
                "dateModified": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z"}
            }}}),
            json!({"id": "a", "type": "T"}),
            json!({"id": "a", "type": "T", "dateCreated": {"type": "DateTime", "value": "yesterday", "metadata": {}}}),
            json!({"id": "a", "type": "T", "dateCreated": {"type": "DateTime", "value": null, "metadata": {}}}),
        ];

        for case in cases {
            assert_eq!(entity(case.clone()).seek_time(), None, "{case}");
        }
    }

    #[test]
    fn an_entity_is_written_as_it_was_served() {
        let served: Map<String, Value> = serde_json::from_str(r#"{"type":"T","id":"a","x":{"type":"Number","value":1}}"#).unwrap();

        assert_eq!(
            serde_json::to_string(&PageEntity::new(served, SeekKey::DateCreated).into_served()).unwrap(),
            r#"{"type":"T","id":"a","x":{"type":"Number","value":1}}"#
        );
    }

    #[test]
    fn a_member_named_twice_reads_as_its_later_value() {
        let served_page = page(
            br#"[{"id":"a","type":"T","dateCreated":{"type":"DateTime","value":"2050-01-01T00:00:00.000Z","metadata":{"dateCreated":{}}},"dateCreated":{"type":"DateTime","value":"2026-11-02T08:00:00.000Z","metadata":{}}}]"#,
        )
        .unwrap();

        assert_eq!(served_page.entities()[0].seek_time().map(BrokerInstant::text), Some("2026-11-02T08:00:00.000Z"));
    }

    #[test]
    fn an_incremental_read_knows_an_entity_by_its_builtin_modification_time() {
        let served = json!({"id": "a", "type": "T",
            "dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z", "metadata": {}},
            "dateModified": {"type": "DateTime", "value": "2026-12-02T09:58:10.004Z", "metadata": {}}});

        let entity = keyed(served, SeekKey::DateModified);

        assert_eq!(entity.seek_time().map(BrokerInstant::text), Some("2026-12-02T09:58:10.004Z"));
    }

    #[test]
    fn a_users_modification_time_with_metadata_is_no_key() {
        let served = json!({"id": "a", "type": "T",
        "dateModified": {"type": "DateTime", "value": "2026-12-02T09:58:10.004Z", "metadata": {
            "dateModified": {"type": "DateTime", "value": "2026-12-02T09:58:10.004Z"}
        }}});

        assert_eq!(keyed(served, SeekKey::DateModified).seek_time(), None);
    }
}
