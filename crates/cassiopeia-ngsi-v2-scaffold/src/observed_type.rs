use crate::observed_attribute::ObservedAttribute;
use cassiopeia_ngsi_v2::{
    attribute_name::AttributeName,
    entity::{
        attribute_member::attribute,
        builtin_attribute::BuiltinAttribute,
        entity_id::EntityId,
        entity_service_path::EntityServicePath,
        entity_type::EntityType,
    },
    served_member::{ID_MEMBER, TYPE_MEMBER, VALUE_MEMBER},
};
use indexmap::{IndexMap, IndexSet};
use serde_json::{Map, Value};

/// What was seen of one NGSI-v2 entity type: the type as served, each id with the service paths it
/// was seen in, the service paths seen, whether an entity had `dateExpires`, and the attributes in
/// the order first seen.
///
/// It is filled by folding one entity at a time, each read as a record of it holds it, and keeps
/// only what the rules decide by. Nothing in it assumes a snapshot: the entities may as well be a
/// sample a broker served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedType {
    /// The type, as served.
    entity_type: EntityType,
    /// Each id, with the service paths an entity of it was seen in, in the order first seen.
    ids: IndexMap<EntityId, IndexSet<EntityServicePath>>,
    /// The service paths an entity was seen in, in the order first seen.
    service_paths: IndexSet<EntityServicePath>,
    /// Whether an entity had the builtin `dateExpires` with a value.
    expires: bool,
    /// The user's attributes, in the order first seen.
    attributes: IndexMap<AttributeName, ObservedAttribute>,
}

impl ObservedType {
    /// What was seen of `entity_type` before any of its entities.
    #[must_use]
    pub fn new(entity_type: EntityType) -> ObservedType {
        ObservedType {
            entity_type,
            ids: IndexMap::new(),
            service_paths: IndexSet::new(),
            expires: false,
            attributes: IndexMap::new(),
        }
    }

    /// Adds the entity `id`, stored under `service_path` when the broker served one, served as
    /// `entity`.
    ///
    /// Each member is read as a record of the entity holds it: a builtin attribute is the entity's,
    /// as [`BuiltinAttribute::of_member`] tells it from a user's attribute of the same name, and a
    /// member that is no attribute is none of the mapping's business.
    pub(crate) fn fold(&mut self, id: EntityId, service_path: Option<EntityServicePath>, entity: Map<String, Value>) {
        let paths = self.ids.entry(id).or_default();
        if let Some(path) = service_path {
            if !self.service_paths.contains(&path) {
                // The set of the type's paths and the set of the id's paths each keep the path.
                self.service_paths.insert(path.clone());
            }
            paths.insert(path);
        }
        for (name, member) in entity {
            if name == ID_MEMBER || name == TYPE_MEMBER {
                continue;
            }
            let name = AttributeName::from(name);
            let Some(member) = attribute(member) else {
                continue;
            };
            match BuiltinAttribute::of_member(&name, &member) {
                Some(BuiltinAttribute::DateExpires) => self.expires |= member.contains_key(VALUE_MEMBER),
                Some(BuiltinAttribute::DateCreated | BuiltinAttribute::DateModified | BuiltinAttribute::ServicePath) => {}
                None => self.attributes.entry(name).or_default().observe(member),
            }
        }
    }

    /// The type, as served.
    #[must_use]
    pub const fn entity_type(&self) -> &EntityType {
        &self.entity_type
    }

    /// Each id, with the service paths an entity of it was seen in, in the order first seen.
    #[must_use]
    pub const fn ids(&self) -> &IndexMap<EntityId, IndexSet<EntityServicePath>> {
        &self.ids
    }

    /// The service paths an entity was seen in, in the order first seen.
    #[must_use]
    pub const fn service_paths(&self) -> &IndexSet<EntityServicePath> {
        &self.service_paths
    }

    /// Whether an entity had the builtin `dateExpires` with a value.
    #[must_use]
    pub const fn expires(&self) -> bool {
        self.expires
    }

    /// The user's attributes, in the order first seen.
    #[must_use]
    pub const fn attributes(&self) -> &IndexMap<AttributeName, ObservedAttribute> {
        &self.attributes
    }
}

#[cfg(test)]
mod tests {
    use crate::observed_types::ObservedTypes;
    use cassiopeia_ngsi_v2::{attribute_name::AttributeName, entity::entity_type::EntityType};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    fn folded(entities: &[Value]) -> ObservedTypes {
        let mut observed = ObservedTypes::default();
        for entity in entities {
            let Value::Object(entity) = entity.clone() else {
                panic!("expected an object");
            };
            observed.fold(entity);
        }
        observed
    }

    #[test]
    fn builtins_are_the_entitys_and_attributes_are_kept_in_the_order_first_seen() {
        let observed = folded(&[
            json!({
                "id": "alert-7",
                "type": "Alert",
                "servicePath": {"type": "Text", "value": "/", "metadata": {}},
                "dateCreated": {"type": "DateTime", "value": "2026-12-02T09:00:00.000Z", "metadata": {}},
                "dateExpires": {"type": "DateTime", "value": "2026-12-03T09:00:00.000Z", "metadata": {}},
                "description": {"type": "Text", "value": "Road closed", "metadata": {}},
                "x": 5
            }),
            json!({"id": "alert-8", "type": "Alert", "severity": {"type": "Text", "value": "high"}, "description": {"type": "Text", "value": "Open"}}),
        ]);
        let alert = observed.get(&EntityType::from("Alert".to_owned())).unwrap();

        assert_eq!(
            alert.attributes().keys().map(AttributeName::as_str).collect::<Vec<_>>(),
            ["description", "severity"]
        );
        assert!(alert.expires());
        assert_eq!(alert.service_paths().iter().map(ToString::to_string).collect::<Vec<_>>(), ["/"]);
        assert_eq!(alert.ids().len(), 2);
    }

    #[test]
    fn a_users_attribute_named_like_a_builtin_is_an_attribute() {
        let observed = folded(&[json!({
            "id": "a",
            "type": "T",
            "dateModified": {"type": "DateTime", "value": "2050-01-01T00:00:00.000Z", "metadata": {"dateCreated": {}, "dateModified": {}}}
        })]);

        let kind = observed.get(&EntityType::from("T".to_owned())).unwrap();
        assert_eq!(kind.attributes().keys().map(AttributeName::as_str).collect::<Vec<_>>(), ["dateModified"]);
    }

    #[test]
    fn a_date_expires_without_a_value_gives_no_expiry() {
        let observed = folded(&[json!({"id": "a", "type": "T", "dateExpires": {"type": "DateTime", "value": null, "metadata": {}}})]);

        assert!(!observed.get(&EntityType::from("T".to_owned())).unwrap().expires());
    }

    #[test]
    fn one_id_keeps_every_path_it_was_seen_in() {
        let observed = folded(&[
            json!({"id": "d-1", "type": "Device", "servicePath": {"type": "Text", "value": "/A", "metadata": {}}}),
            json!({"id": "d-1", "type": "Device", "servicePath": {"type": "Text", "value": "/B", "metadata": {}}}),
        ]);
        let device = observed.get(&EntityType::from("Device".to_owned())).unwrap();

        assert_eq!(device.ids()[0].iter().map(ToString::to_string).collect::<Vec<_>>(), ["/A", "/B"]);
    }
}
