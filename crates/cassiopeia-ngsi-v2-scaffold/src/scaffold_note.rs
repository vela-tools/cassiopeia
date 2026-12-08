use crate::reservation::Reservation;
use cassiopeia_mapping::template::TemplateSource;
use cassiopeia_ngsi_ld::{
    entity::{name::NameBuf, type_name::TypeName},
    qualified_data_model::QualifiedDataModel,
};
use cassiopeia_ngsi_v2::{
    attribute_name::AttributeName,
    attribute_type::AttributeType,
    entity::{entity_id::EntityId, entity_service_path::EntityServicePath, entity_type::EntityType},
    metadata_name::MetadataName,
};
use derive_more::Display;
use serde_json::Value;
use std::{borrow::Cow, fmt};

/// The attribute, or the metadata of an attribute, a note is about.
#[derive(Debug, Clone, PartialEq, Eq, Display)]
pub enum NotedMember {
    /// An attribute, by its name as served.
    #[display("`{_0}`")]
    Attribute(AttributeName),
    /// A metadata of an attribute, by their names as served.
    #[display("the metadata `{metadata}` of `{attribute}`")]
    Metadata {
        /// The attribute.
        attribute: AttributeName,
        /// The metadata.
        metadata: MetadataName,
    },
}

impl NotedMember {
    /// The member's own name as served: the attribute's, or the metadata's.
    #[must_use]
    pub fn served(&self) -> &str {
        match self {
            NotedMember::Attribute(attribute) => attribute.as_str(),
            NotedMember::Metadata { metadata, .. } => metadata.as_str(),
        }
    }
}

/// One thing the rules could not decide, or had to change, in the mapping of an entity type: a line
/// for whoever reads the mapping before it runs, naming the attribute or metadata. A note is no
/// error: the mapping is written all the same. The type it is about is named beside it (see
/// [`TypeNotes`](crate::type_notes::TypeNotes)).
#[derive(Debug, Clone, PartialEq, Eq, Display)]
pub enum ScaffoldNote {
    /// The type is no NGSI-LD type name (ETSI GS CIM 009 v1.9.1 clause 4.6.2).
    #[display("the type is no NGSI-LD type name; its entities are written as `{written}`")]
    TypeRepaired {
        /// The type name it is written as.
        written: TypeName,
    },
    /// The type repairs to the type name of another type.
    #[display("the type repairs to the type name of `{first}`; its entities are written as `{written}`")]
    TypeCollided {
        /// The type that took the name first.
        first: EntityType,
        /// The type name it is written as.
        written: TypeName,
    },
    /// A name is no NGSI-LD name (clause 4.6.2).
    #[display("{member} is no NGSI-LD name; it is written as `{written}`")]
    NameRepaired {
        /// What the name names.
        member: NotedMember,
        /// The name it is written as.
        written: NameBuf,
    },
    /// A name repairs to the name of another attribute, or another metadata, of the type.
    #[display("{member} repairs to the name of {first}; it is written as `{written}`")]
    NameCollided {
        /// What the name names.
        member: NotedMember,
        /// What took the name first.
        first: NotedMember,
        /// The name it is written as.
        written: NameBuf,
    },
    /// A name the mapping reader keeps is followed by `_`.
    #[display("{member} is written as `{written}`: {reservation}")]
    NameReserved {
        /// What the name names.
        member: NotedMember,
        /// Why the name is kept.
        reservation: Reservation,
        /// The name it is written as.
        written: NameBuf,
    },
    /// An attribute is served under types of several kinds.
    #[display("{member} is served as {}, types of several kinds; it is written as a Property", listed(types))]
    SeveralKinds {
        /// The attribute or metadata.
        member: NotedMember,
        /// Its types, in the order first seen.
        types: Vec<AttributeType>,
    },
    /// An attribute of a geometry type other than the five location types.
    #[display("{member} is of the type `{served}`, which the record reads no geometry of; it is written as a Property holding the value as served")]
    GeometryAsServed {
        /// The attribute or metadata.
        member: NotedMember,
        /// Its type.
        served: AttributeType,
    },
    /// An attribute of the type `Date` or `Time`.
    #[display("{member} is of the type `{served}`; it is written as a Property holding the text as served, not read as a date or a time")]
    DateOrTimeAsServed {
        /// The attribute or metadata.
        member: NotedMember,
        /// Its type.
        served: AttributeType,
    },
    /// A value holds a key a broker that expands the entity refuses (clause 4.5.1).
    #[display("a value of {member} holds a key a broker would expand; it is written as a JsonProperty")]
    JsonProperty {
        /// The attribute or metadata.
        member: NotedMember,
    },
    /// Such a value is an array that also holds an item that is no object, which no `JsonProperty`
    /// carries (clause 4.5.24.2).
    #[display("a value of {member} is an array holding a key a broker would expand and an item that is no object; it is left out")]
    LeftOut {
        /// The attribute or metadata.
        member: NotedMember,
    },
    /// A name no template can read: it holds a `\` or both quotes.
    #[display("no template can read the name of {member}; it is left out")]
    UnreadableName {
        /// The attribute or metadata.
        member: NotedMember,
    },
    /// A relationship's target type was taken from its name.
    #[display("{member} is taken to point at `{target}`, by its name; check its object and objectType")]
    TargetGuessed {
        /// The attribute or metadata.
        member: NotedMember,
        /// The type it points at.
        target: TypeName,
    },
    /// A relationship's target type is unknown.
    #[display("the type {member} points at is unknown; it is written as a Property holding the value as served")]
    TargetUnknown {
        /// The attribute or metadata.
        member: NotedMember,
    },
    /// A relationship's values are arrays and ids outside the namespace, which no URI template
    /// writes.
    #[display("{member} holds arrays and ids outside the `urn:ngsi-ld:` namespace; it is written as a Property holding the value as served")]
    IdsOutsideNamespace {
        /// The attribute or metadata.
        member: NotedMember,
    },
    /// A relationship's `objectType` metadata names another type than its name.
    #[display("the objectType metadata of {member} names `{object_type}` and its name `{by_name}`; it points at `{object_type}`")]
    ObjectTypeAgainstName {
        /// The attribute.
        member: NotedMember,
        /// The type the metadata names.
        object_type: TypeName,
        /// The type the name names.
        by_name: TypeName,
    },
    /// A relationship's `objectType` metadata differs between entities.
    #[display("the objectType metadata of {member} differs between entities; it is not written")]
    ObjectTypeDiffers {
        /// The attribute.
        member: NotedMember,
    },
    /// A relationship's `objectType` metadata is no type name.
    #[display("the objectType metadata `{}` of {member} is no type name; it is not written", served_text(served))]
    ObjectTypeIllegal {
        /// The attribute.
        member: NotedMember,
        /// The value, as served.
        served: Value,
    },
    /// Ids of the type are in more than one service path.
    #[display(
        "the id `{id}` is in {}{}; their records merge into one entity, unless the id holds the service path: `{id_form}`",
        listed(paths),
        others(*more)
    )]
    IdInSeveralPaths {
        /// The first such id.
        id: EntityId,
        /// The paths it is in.
        paths: Vec<EntityServicePath>,
        /// How many other ids are in several paths.
        more: usize,
        /// The id form that includes the service path.
        id_form: TemplateSource,
    },
    /// A service path gives no scope (clause 4.18).
    #[display("the service path `{path}` gives no scope")]
    NoScope {
        /// The path.
        path: EntityServicePath,
    },
    /// An attribute's time is under `TimeInstant` in some entities and `timestamp` in others.
    #[display("{member} has its time under `TimeInstant` in some entities and `timestamp` in others; observedAt reads either")]
    MixedObservedTimes {
        /// The attribute.
        member: NotedMember,
    },
    /// An attribute carries both `TimeInstant` and `timestamp`.
    #[display("{member} carries both `TimeInstant` and `timestamp`; observedAt reads `TimeInstant`")]
    BothObservedTimes {
        /// The attribute.
        member: NotedMember,
    },
    /// A metadata of a location type.
    #[display(
        "{member} is of the type `{served}`, and the record reads a geometry of attributes only; it is written as a sub-Property holding the value as served"
    )]
    LocationMetadata {
        /// The metadata.
        member: NotedMember,
        /// Its type.
        served: AttributeType,
    },
    /// Smart Data Models of the type's name.
    #[display("Smart Data Models of its name, which dataModel could name: {}", listed(models))]
    DataModels {
        /// The models, in the catalog's order.
        models: Vec<QualifiedDataModel>,
    },
}

/// `items`, each in backticks, joined by commas, the last by `and`.
fn listed<T: fmt::Display>(items: &[T]) -> String {
    let quoted: Vec<String> = items.iter().map(|item| format!("`{item}`")).collect();
    match quoted.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

/// The words counting `more` other ids, or none.
fn others(more: usize) -> String {
    match more {
        0 => String::new(),
        1 => " (and one other id is in several paths)".to_owned(),
        more => format!(" (and {more} other ids are in several paths)"),
    }
}

/// A value as a note quotes it: text as it is, anything else as JSON.
fn served_text(value: &Value) -> Cow<'_, str> {
    match value {
        Value::String(text) => Cow::Borrowed(text),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => Cow::Owned(value.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use crate::scaffold_note::{NotedMember, ScaffoldNote};
    use cassiopeia_mapping::template::TemplateSource;
    use cassiopeia_ngsi_ld::entity::name::NameBuf;
    use cassiopeia_ngsi_v2::{
        attribute_name::AttributeName,
        entity::{entity_id::EntityId, entity_service_path::EntityServicePath},
        metadata_name::MetadataName,
    };
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn attribute(name: &str) -> NotedMember {
        NotedMember::Attribute(AttributeName::from(name.to_owned()))
    }

    #[test]
    fn a_note_names_the_member() {
        let note = ScaffoldNote::NameRepaired {
            member: attribute("temperature-max"),
            written: NameBuf::new("temperature_max").unwrap(),
        };

        assert_eq!(note.to_string(), "`temperature-max` is no NGSI-LD name; it is written as `temperature_max`");
    }

    #[test]
    fn a_metadata_is_named_with_its_attribute_and_served_by_its_own_name() {
        let member = NotedMember::Metadata {
            attribute: AttributeName::from("NO2".to_owned()),
            metadata: MetadataName::from("value".to_owned()),
        };

        assert_eq!(member.to_string(), "the metadata `value` of `NO2`");
        assert_eq!(member.served(), "value");
        assert_eq!(attribute("NO2").served(), "NO2");
    }

    #[test]
    fn a_list_is_joined_and_other_ids_are_counted() {
        let note = ScaffoldNote::IdInSeveralPaths {
            id: EntityId::from("d-1".to_owned()),
            paths: vec![EntityServicePath::from("/A".to_owned()), EntityServicePath::from("/B".to_owned())],
            more: 2,
            id_form: TemplateSource::new("x"),
        };

        assert_eq!(
            note.to_string(),
            "the id `d-1` is in `/A` and `/B` (and 2 other ids are in several paths); their records merge into one entity, unless the id holds the service path: `x`"
        );
    }

    #[test]
    fn an_object_type_that_is_no_type_name_is_quoted_as_served() {
        for (served, quoted) in [(json!("Room-1"), "Room-1"), (json!(5), "5"), (json!({"a": 1}), r#"{"a":1}"#)] {
            let note = ScaffoldNote::ObjectTypeIllegal {
                member: attribute("refDevice"),
                served,
            };

            assert_eq!(
                note.to_string(),
                format!("the objectType metadata `{quoted}` of `refDevice` is no type name; it is not written")
            );
        }
    }
}
