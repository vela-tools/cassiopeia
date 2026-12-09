use crate::{
    entity::{builtin_attribute::BuiltinAttribute, entity_id::EntityId, entity_service_path::EntityServicePath, entity_type::EntityType},
    served_member::{ID_MEMBER, TYPE_MEMBER},
};
use derive_more::Display;
use getset::Getters;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// What tells one entity of a broker from every other of its tenant: the service path it is stored
/// under, when the broker served it, its type and its id.
///
/// Equal keys are one entity to a read, and a cursor keeps the keys of the entities it has seen. Keys
/// are ordered by service path, then type, then id. The
/// path is read only from the builtin attribute `servicePath`: a member of that name with metadata is
/// a user's attribute, and an entity a broker serves without its path is identified by its type and
/// id alone.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Display, Getters, Serialize, Deserialize)]
#[display("`{id}` of type `{kind}`{}", in_path(service_path.as_ref()))]
pub struct EntityKey {
    /// The service path the entity is stored under, when the broker served it.
    service_path: Option<EntityServicePath>,
    /// The entity's type.
    #[getset(get = "pub")]
    kind: EntityType,
    /// The entity's id.
    #[getset(get = "pub")]
    id: EntityId,
}

impl EntityKey {
    /// The key of the entity a broker served as `entity`, or `None` when its `id` or its `type` is no
    /// text.
    #[must_use]
    pub fn of(entity: &Map<String, Value>) -> Option<EntityKey> {
        let id = entity.get(ID_MEMBER).and_then(Value::as_str)?;
        let kind = entity.get(TYPE_MEMBER).and_then(Value::as_str)?;
        let service_path = BuiltinAttribute::ServicePath.served_text(entity);
        // The key owns its texts, while the entity is written as it was served.
        Some(EntityKey {
            service_path: service_path.map(|path| EntityServicePath::from(path.to_owned())),
            kind: EntityType::from(kind.to_owned()),
            id: EntityId::from(id.to_owned()),
        })
    }

    // The service path is written by hand: a derived getter would return `&Option<T>`, while a
    // reader wants `Option<&T>`.

    /// The service path the entity is stored under, when the broker served it.
    #[must_use]
    pub const fn service_path(&self) -> Option<&EntityServicePath> {
        self.service_path.as_ref()
    }

    /// The service path, the type and the id, taken out of the key.
    #[must_use]
    pub fn into_parts(self) -> (Option<EntityServicePath>, EntityType, EntityId) {
        (self.service_path, self.kind, self.id)
    }
}

/// Why the key of an entity a broker served holds no service path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathAbsence<'k> {
    /// The broker served no `servicePath`, as one older than Orion 3.11.0 serves none.
    NotServed,
    /// A user's attribute named `servicePath` was served where the builtin would be, in the entity of
    /// this key.
    Shadowed(&'k EntityKey),
}

impl PathAbsence<'_> {
    /// Why `key`, the key of the entity a broker served as `entity`, holds no service path, or `None`
    /// when it holds one.
    #[must_use]
    pub fn of<'k>(key: &'k EntityKey, entity: &Map<String, Value>) -> Option<PathAbsence<'k>> {
        key.service_path.is_none().then(|| {
            if BuiltinAttribute::ServicePath.shadowed_in(entity) {
                PathAbsence::Shadowed(key)
            } else {
                PathAbsence::NotServed
            }
        })
    }
}

/// The words that name the service path `path` of a key, or none for a key without one.
fn in_path(path: Option<&EntityServicePath>) -> String {
    path.map_or_else(String::new, |path| format!(" in `{path}`"))
}

#[cfg(test)]
mod tests {
    use crate::entity::entity_key::{EntityKey, PathAbsence};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};

    fn entity(value: Value) -> Map<String, Value> {
        let Value::Object(members) = value else {
            panic!("expected an object");
        };
        members
    }

    /// E1 of the issue's fixture, cut to the members that identify it.
    fn e1() -> Value {
        json!({
            "id": "Madrid-28079004",
            "type": "AirQualityObserved",
            "servicePath": {"type": "Text", "value": "/Madrid/Stations", "metadata": {}},
            "dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z", "metadata": {}}
        })
    }

    #[test]
    fn an_entity_is_identified_by_its_path_type_and_id() {
        let key = EntityKey::of(&entity(e1())).unwrap();

        assert_eq!(key.id().to_string(), "Madrid-28079004");
        assert_eq!(key.kind().to_string(), "AirQualityObserved");
        assert_eq!(key.service_path().map(ToString::to_string), Some("/Madrid/Stations".to_owned()));
        assert_eq!(key.to_string(), "`Madrid-28079004` of type `AirQualityObserved` in `/Madrid/Stations`");
    }

    #[test]
    fn a_key_parts_into_its_path_type_and_id() {
        let (path, kind, id) = EntityKey::of(&entity(e1())).unwrap().into_parts();

        assert_eq!(path.map(String::from), Some("/Madrid/Stations".to_owned()));
        assert_eq!(String::from(kind), "AirQualityObserved");
        assert_eq!(String::from(id), "Madrid-28079004");
    }

    #[test]
    fn an_entity_without_its_service_path_is_identified_by_its_type_and_id() {
        let mut served = entity(e1());
        served.remove("servicePath");

        let key = EntityKey::of(&served).unwrap();

        assert_eq!(key.service_path(), None);
        assert_eq!(key.to_string(), "`Madrid-28079004` of type `AirQualityObserved`");
    }

    #[test]
    fn a_service_path_with_metadata_is_the_users_attribute_and_names_no_path() {
        let mut served = entity(e1());
        served.insert(
            "servicePath".to_owned(),
            json!({"type": "Text", "value": "/Elsewhere", "metadata": {"dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z"}}}),
        );

        assert_eq!(EntityKey::of(&served).unwrap().service_path(), None);
    }

    #[test]
    fn a_key_without_a_path_says_whether_a_users_attribute_stood_in_its_place() {
        let served = entity(e1());
        let in_path = EntityKey::of(&served).unwrap();
        let mut without = entity(e1());
        without.remove("servicePath");
        let unserved = EntityKey::of(&without).unwrap();
        let mut shadowed = entity(e1());
        shadowed.insert(
            "servicePath".to_owned(),
            json!({"type": "Text", "value": "/Elsewhere", "metadata": {"dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z"}}}),
        );
        let shadowed_key = EntityKey::of(&shadowed).unwrap();

        assert_eq!(PathAbsence::of(&in_path, &served), None);
        assert_eq!(PathAbsence::of(&unserved, &without), Some(PathAbsence::NotServed));
        assert_eq!(PathAbsence::of(&shadowed_key, &shadowed), Some(PathAbsence::Shadowed(&shadowed_key)));
    }

    #[test]
    fn an_entity_whose_id_or_type_is_no_text_has_no_key() {
        for served in [json!({"id": 5, "type": "T"}), json!({"id": "a", "type": null}), json!({"id": "a"}), json!({})] {
            assert_eq!(EntityKey::of(&entity(served.clone())), None, "{served}");
        }
    }

    #[test]
    fn keys_are_ordered_by_service_path_then_type_then_id() {
        let key = |path: Option<&str>, kind: &str, id: &str| {
            let mut served = json!({"id": id, "type": kind});
            if let Some(path) = path {
                served["servicePath"] = json!({"type": "Text", "value": path, "metadata": {}});
            }
            EntityKey::of(&entity(served)).unwrap()
        };

        let mut keys = vec![
            key(Some("/B"), "A", "a"),
            key(Some("/A"), "B", "a"),
            key(Some("/A"), "A", "b"),
            key(Some("/A"), "A", "a"),
            key(None, "Z", "z"),
        ];
        keys.sort();

        assert_eq!(
            keys,
            [
                key(None, "Z", "z"),
                key(Some("/A"), "A", "a"),
                key(Some("/A"), "A", "b"),
                key(Some("/A"), "B", "a"),
                key(Some("/B"), "A", "a"),
            ]
        );
    }

    #[test]
    fn a_key_without_a_service_path_and_one_with_stay_two_keys_once_stored() {
        let mut served = entity(json!({"id": "d-17", "type": "Device",
            "servicePath": {"type": "Text", "value": "/Madrid/Devices", "metadata": {}}}));
        let in_path = EntityKey::of(&served).unwrap();
        served.remove("servicePath");
        let without = EntityKey::of(&served).unwrap();

        let stored = |key: &EntityKey| serde_json::from_str::<EntityKey>(&serde_json::to_string(key).unwrap()).unwrap();

        assert_eq!(stored(&in_path), in_path);
        assert_eq!(stored(&without), without);
        assert!(stored(&in_path) != stored(&without), "the keys differ in their path");
    }
}
