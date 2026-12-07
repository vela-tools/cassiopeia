//! What the rule tests scaffold a case with: the entities of one type as a broker serves them, run
//! through the entry point, and the mapping it printed read back.

use crate::{
    observed_types::ObservedTypes,
    percent_decoding::PercentDecoding,
    scaffold::scaffold,
    scaffolded_mapping::ScaffoldedMapping,
    type_naming::TypeNaming,
};
use cassiopeia_mapping_v5::entity_keys::ENTITY_MEMBERS;
use cassiopeia_ngsi_ld::qualified_data_model::QualifiedDataModel;
use cassiopeia_ngsi_v2::entity::entity_type::EntityType;
use serde_json::{Map, Value, json};

/// The entities to scaffold one type of, the models of the type's name and the decoding asked for.
pub struct Case {
    /// The type scaffolded, as served.
    entity_type: &'static str,
    /// The entities, as a broker serves them, of this type and of any other.
    entities: Vec<Value>,
    /// The Smart Data Models of the type's name.
    data_models: Vec<QualifiedDataModel>,
    /// The decoding asked for.
    decoding: PercentDecoding,
}

impl Case {
    /// The case of `entities`, scaffolded for `entity_type`.
    pub fn new(entity_type: &'static str, entities: impl IntoIterator<Item = Value>) -> Case {
        Case {
            entity_type,
            entities: entities.into_iter().collect(),
            data_models: Vec::new(),
            decoding: PercentDecoding::AsServed,
        }
    }

    /// This case, with `models` of the type's name in the catalog.
    pub fn with_models(mut self, models: &[&str]) -> Case {
        self.data_models = models.iter().map(|model| model.parse().unwrap()).collect();
        self
    }

    /// This case, with text values decoded.
    pub const fn decoded(mut self) -> Case {
        self.decoding = PercentDecoding::Decoded;
        self
    }

    /// The mapping the rules write for the case.
    pub fn scaffolded(&self) -> Scaffolded {
        let mut observed = ObservedTypes::default();
        for entity in &self.entities {
            let Value::Object(entity) = entity.clone() else {
                panic!("expected an object");
            };
            observed.fold(entity);
        }
        let naming = TypeNaming::new(observed.entity_types()).unwrap();
        let mapping = scaffold(
            observed.get(&EntityType::from(self.entity_type.to_owned())).unwrap(),
            &naming,
            &self.data_models,
            self.decoding,
        )
        .unwrap();
        let printed: Value = serde_json5::from_str(mapping.text()).unwrap();
        let Some((label, Value::Object(template))) = printed["entities"].as_object().and_then(|entities| entities.iter().next()) else {
            panic!("expected one entity template");
        };
        Scaffolded {
            label: label.clone(),
            template: template.clone(),
            mapping,
        }
    }
}

/// The mapping the rules wrote for a case, with its one entity template read back from the text.
pub struct Scaffolded {
    /// The label of the entity template.
    pub label: String,
    /// The entity template, as printed.
    pub template: Map<String, Value>,
    /// The mapping.
    pub mapping: ScaffoldedMapping,
}

impl Scaffolded {
    /// The member `key` of the entity template, as printed.
    pub fn member(&self, key: &str) -> Option<&Value> {
        self.template.get(key)
    }

    /// The keys of the entity template that name attributes, in the order printed.
    pub fn attributes(&self) -> Vec<&str> {
        self.template.keys().map(String::as_str).filter(|key| !ENTITY_MEMBERS.contains(key)).collect()
    }

    /// The notes, as printed.
    pub fn notes(&self) -> Vec<String> {
        self.mapping.notes().iter().map(ToString::to_string).collect()
    }
}

/// An entity of `entity_type` identified as `id`, with the members `members` as served.
pub fn entity(entity_type: &str, id: &str, members: Value) -> Value {
    let mut entity = json!({"id": id, "type": entity_type});
    if let (Value::Object(entity), Value::Object(members)) = (&mut entity, members) {
        entity.extend(members);
    }
    entity
}

/// An attribute of the type `kind` holding `value`, without metadata.
pub fn attribute(kind: &str, value: Value) -> Value {
    with_metadata(kind, value, json!({}))
}

/// An attribute of the type `kind` holding `value`, with `metadata`.
pub fn with_metadata(kind: &str, value: Value, metadata: Value) -> Value {
    let mut attribute = Map::new();
    attribute.insert("type".to_owned(), json!(kind));
    attribute.insert("value".to_owned(), value);
    attribute.insert("metadata".to_owned(), metadata);
    Value::Object(attribute)
}

/// A `Device` entity `d-17` with the attributes `attributes`.
pub fn device(attributes: Value) -> Case {
    Case::new("Device", [entity("Device", "d-17", attributes)])
}

/// A `Device` entity `d-17` whose one attribute `n`, a `Number`, carries `metadata`.
pub fn number_with(metadata: Value) -> Case {
    device(json!({"n": with_metadata("Number", json!(22), metadata)}))
}

/// The entities `d-17` to `d-19` of `Device`, one per value of the attribute `name`, each of the type
/// `kind`.
pub fn values_of(name: &str, kind: &str, values: &[Value]) -> Case {
    let ids = ["d-17", "d-18", "d-19"];
    Case::new(
        "Device",
        values.iter().zip(ids).map(|(value, id)| {
            let mut members = Map::new();
            members.insert(name.to_owned(), attribute(kind, value.clone()));
            entity("Device", id, Value::Object(members))
        }),
    )
}
