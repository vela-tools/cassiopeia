use crate::{
    entity::{broker_instant::BrokerInstant, builtin_attribute::BuiltinAttribute, entity_key::EntityKey},
    paging::json_kind::JsonKind,
};
use serde_json::{Map, Value};
use thiserror::Error;

/// One entity of a page, as the broker served it, with what a read pages by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageEntity {
    /// What identifies the entity, when its `id` and its `type` are text.
    key: Option<EntityKey>,
    /// When the entity was created, when the broker served it.
    created: Option<BrokerInstant>,
    /// The entity's JSON as the broker served it.
    served: Map<String, Value>,
}

/// One page a broker answered a read with: its entities, in the order served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityPage(Vec<PageEntity>);

/// Why a body is no page of entities.
#[derive(Debug, Error)]
pub enum PageDefect {
    /// The body is no JSON.
    #[error("the page is no JSON")]
    NotJson {
        /// Why the body is no JSON.
        source: serde_json::Error,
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
    /// The entity a broker served as `served`.
    ///
    /// Its creation time is known when the broker served the builtin `dateCreated` and its value reads
    /// as an instant. A member of that name with metadata is a user's attribute, which the broker
    /// serves in the builtin's place while it still orders and filters by the builtin, so its value
    /// says nothing about where the entity sits in a read.
    #[must_use]
    pub fn new(served: Map<String, Value>) -> PageEntity {
        let created = BuiltinAttribute::DateCreated
            .served_text(&served)
            .and_then(|text| BrokerInstant::try_from(text).ok());
        PageEntity {
            key: EntityKey::of(&served),
            created,
            served,
        }
    }

    /// What identifies the entity, when its `id` and its `type` are text.
    #[must_use]
    pub const fn key(&self) -> Option<&EntityKey> {
        self.key.as_ref()
    }

    /// When the entity was created, when the broker served it.
    #[must_use]
    pub const fn created(&self) -> Option<&BrokerInstant> {
        self.created.as_ref()
    }

    /// Consumes the entity and returns its JSON as the broker served it.
    #[must_use]
    pub fn into_served(self) -> Map<String, Value> {
        self.served
    }
}

impl EntityPage {
    /// Reads a page from the body a broker answered with: a JSON array of entities, each an object.
    ///
    /// A member an entity names twice reads as its later value, which for a broker that serves a
    /// builtin after a user's attribute of the same name is the builtin.
    ///
    /// # Errors
    ///
    /// Returns [`PageDefect::NotJson`] for a body that is no JSON, [`PageDefect::NotAnArray`] for one
    /// that is no array, and [`PageDefect::ItemNotAnObject`] for an array with an item that is no
    /// object.
    pub fn from_body(body: &[u8]) -> Result<EntityPage, PageDefect> {
        let items = match serde_json::from_slice(body).map_err(|source| PageDefect::NotJson { source })? {
            Value::Array(items) => items,
            other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => {
                return Err(PageDefect::NotAnArray { found: JsonKind::from(&other) });
            }
        };
        items
            .into_iter()
            .enumerate()
            .map(|(index, item)| match item {
                Value::Object(served) => Ok(PageEntity::new(served)),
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
        paging::{
            entity_page::{EntityPage, PageDefect, PageEntity},
            json_kind::JsonKind,
        },
    };
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};

    fn entity(value: Value) -> PageEntity {
        let Value::Object(served) = value else {
            panic!("expected an object");
        };
        PageEntity::new(served)
    }

    fn ids(page: &EntityPage) -> Vec<String> {
        page.entities().iter().filter_map(PageEntity::key).map(|key| key.id().to_string()).collect()
    }

    #[test]
    fn an_array_of_objects_is_a_page_of_entities_in_the_order_served() {
        let page = EntityPage::from_body(br#"[{"id":"a","type":"T"},{"id":"b","type":"T"}]"#).unwrap();

        assert_eq!(ids(&page), ["a", "b"]);
        assert_eq!(EntityPage::from_body(b"[]").unwrap().entities(), []);
    }

    #[test]
    fn a_body_that_is_no_array_of_objects_is_refused_for_what_it_is() {
        assert!(matches!(
            EntityPage::from_body(br#"{"error":"x"}"#),
            Err(PageDefect::NotAnArray { found: JsonKind::Object })
        ));
        assert!(matches!(
            EntityPage::from_body(b"[1]"),
            Err(PageDefect::ItemNotAnObject {
                position: 1,
                found: JsonKind::Number
            })
        ));
        assert!(matches!(EntityPage::from_body(b"not json"), Err(PageDefect::NotJson { .. })));
    }

    #[test]
    fn a_defect_says_what_was_found() {
        assert_eq!(EntityPage::from_body(b"<html></html>").unwrap_err().to_string(), "the page is no JSON");
        assert_eq!(
            EntityPage::from_body(br#"[{"id":"a","type":"T"},"b"]"#).unwrap_err().to_string(),
            "item 2 of the page is a JSON string, not an object"
        );
        assert_eq!(
            EntityPage::from_body(br#"{"error":"x"}"#).unwrap_err().to_string(),
            "the page is a JSON object, not an array of entities"
        );
    }

    #[test]
    fn a_builtin_creation_time_is_known_as_its_instant_with_its_text() {
        let served = entity(json!({"id": "a", "type": "T", "dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z", "metadata": {}}}));

        let created = served.created().unwrap();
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
            assert_eq!(entity(case.clone()).created(), None, "{case}");
        }
    }

    #[test]
    fn an_entity_is_written_as_it_was_served() {
        let served: Map<String, Value> = serde_json::from_str(r#"{"type":"T","id":"a","x":{"type":"Number","value":1}}"#).unwrap();

        assert_eq!(
            serde_json::to_string(&PageEntity::new(served).into_served()).unwrap(),
            r#"{"type":"T","id":"a","x":{"type":"Number","value":1}}"#
        );
    }

    #[test]
    fn a_member_named_twice_reads_as_its_later_value() {
        let page = EntityPage::from_body(
            br#"[{"id":"a","type":"T","dateCreated":{"type":"DateTime","value":"2050-01-01T00:00:00.000Z","metadata":{"dateCreated":{}}},"dateCreated":{"type":"DateTime","value":"2026-11-02T08:00:00.000Z","metadata":{}}}]"#,
        )
        .unwrap();

        assert_eq!(page.entities()[0].created().map(BrokerInstant::text), Some("2026-11-02T08:00:00.000Z"));
    }
}
