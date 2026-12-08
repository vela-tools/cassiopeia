use crate::{observed_type::ObservedType, type_request::TypeRequest};
use cassiopeia_ngsi_v2::{
    entity::{entity_key::EntityKey, entity_type::EntityType},
    types_listing::listed_type::ListedType,
};
use indexmap::IndexMap;
use serde_json::{Map, Value};

/// What was seen of every entity type of a snapshot, or of a broker's sample and its listing of its
/// entity types, in the order each type was first seen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObservedTypes {
    /// What was seen of each type, keyed by the type as served.
    types: IndexMap<EntityType, ObservedType>,
}

impl ObservedTypes {
    /// Adds the entity served as `entity` to what was seen of its type. An entity without a text `id`
    /// and `type` gives no record, so it adds nothing.
    pub fn fold(&mut self, entity: Map<String, Value>) {
        let Some(key) = EntityKey::of(&entity) else {
            return;
        };
        let (service_path, entity_type, id) = key.into_parts();
        self.types
            // What was seen of the type names it, apart from the key it is found by.
            .entry(entity_type)
            .or_insert_with_key(|entity_type| ObservedType::new(entity_type.clone()))
            .fold(id, service_path, entity);
    }

    /// Adds what the broker's listing of its entity types tells of the type `listed`, once every
    /// entity of its sample was folded: the type, when no entity of it was, its count, and its
    /// attributes and their types (see [`ObservedType`]), with `request`, whether a request could ask
    /// for its sample. Every type the listing names is known so, whether a mapping is written for it
    /// or not.
    pub fn add_listed(&mut self, listed: ListedType, request: TypeRequest) {
        let (entity_type, count, attributes) = listed.into_parts();
        self.types
            // What was seen of the type names it, apart from the key it is found by.
            .entry(entity_type)
            .or_insert_with_key(|entity_type| ObservedType::new(entity_type.clone()))
            .add_listed(count, attributes, request);
    }

    /// What was seen of `entity_type`, if any of its entities was seen or the listing names it.
    #[must_use]
    pub fn get(&self, entity_type: &EntityType) -> Option<&ObservedType> {
        self.types.get(entity_type)
    }

    /// What was seen of each type, in the order each type was first seen.
    pub fn iter(&self) -> impl Iterator<Item = &ObservedType> {
        self.types.values()
    }

    /// The types seen or listed, in the order each was first seen.
    pub fn entity_types(&self) -> impl Iterator<Item = &EntityType> {
        self.types.keys()
    }
}

#[cfg(test)]
mod tests {
    use crate::observed_types::ObservedTypes;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    #[test]
    fn types_are_kept_in_the_order_first_seen_and_an_unidentified_entity_adds_none() {
        let mut observed = ObservedTypes::default();
        for entity in [
            json!({"id": "d-17", "type": "Device"}),
            json!({"id": "a", "type": "Alert"}),
            json!({"id": 5, "type": "Zone"}),
            json!({"type": "Zone"}),
            json!({"id": "d-18", "type": "Device"}),
        ] {
            let Value::Object(entity) = entity else {
                panic!("expected an object");
            };
            observed.fold(entity);
        }

        assert_eq!(observed.entity_types().map(ToString::to_string).collect::<Vec<_>>(), ["Device", "Alert"]);
        assert_eq!(observed.iter().map(|kind| kind.ids().len()).collect::<Vec<_>>(), [2, 1]);
    }
}
