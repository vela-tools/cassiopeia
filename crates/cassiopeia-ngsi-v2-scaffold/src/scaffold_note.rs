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
use std::fmt::Display as FmtDisplay;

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

/// One thing the rules could not decide, or had to change, for an entity type: a line for whoever
/// reads the mapping before it runs, naming the NGSI-v2 type, as served, and the attribute or
/// metadata. A note is no error: the mapping is written all the same.
#[derive(Debug, Clone, PartialEq, Eq, Display)]
pub enum ScaffoldNote {
    /// The type is no NGSI-LD type name (ETSI GS CIM 009 v1.9.1 clause 4.6.2).
    #[display("`{entity_type}` is no NGSI-LD type name; its entities are written as `{written}`")]
    TypeRepaired {
        /// The type.
        entity_type: EntityType,
        /// The type name it is written as.
        written: TypeName,
    },
    /// The type repairs to the type name of another type.
    #[display("`{entity_type}` repairs to the type name of `{first}`; its entities are written as `{written}`")]
    TypeCollided {
        /// The type.
        entity_type: EntityType,
        /// The type that took the name first.
        first: EntityType,
        /// The type name it is written as.
        written: TypeName,
    },
    /// A name is no NGSI-LD name (clause 4.6.2).
    #[display("`{entity_type}`: {member} is no NGSI-LD name; it is written as `{written}`")]
    NameRepaired {
        /// The type.
        entity_type: EntityType,
        /// What the name names.
        member: NotedMember,
        /// The name it is written as.
        written: NameBuf,
    },
    /// A name repairs to the name of another attribute, or another metadata, of the type.
    #[display("`{entity_type}`: {member} repairs to the name of {first}; it is written as `{written}`")]
    NameCollided {
        /// The type.
        entity_type: EntityType,
        /// What the name names.
        member: NotedMember,
        /// What took the name first.
        first: NotedMember,
        /// The name it is written as.
        written: NameBuf,
    },
    /// A name the mapping reader keeps is followed by `_`.
    #[display("`{entity_type}`: {member} is written as `{written}`: {reservation}")]
    NameReserved {
        /// The type.
        entity_type: EntityType,
        /// What the name names.
        member: NotedMember,
        /// Why the name is kept.
        reservation: Reservation,
        /// The name it is written as.
        written: NameBuf,
    },
    /// An attribute is served under types of several kinds.
    #[display("`{entity_type}`: {member} is served as {}, types of several kinds; it is written as a Property", listed(types))]
    SeveralKinds {
        /// The type.
        entity_type: EntityType,
        /// The attribute or metadata.
        member: NotedMember,
        /// Its types, in the order first seen.
        types: Vec<AttributeType>,
    },
    /// An attribute of a geometry type other than the five location types.
    #[display(
        "`{entity_type}`: {member} is of the type `{served}`, which the record reads no geometry of; it is written as a Property holding the value as served"
    )]
    GeometryAsServed {
        /// The type.
        entity_type: EntityType,
        /// The attribute or metadata.
        member: NotedMember,
        /// Its type.
        served: AttributeType,
    },
    /// An attribute of the type `Date` or `Time`.
    #[display("`{entity_type}`: {member} is of the type `{served}`; it is written as a Property holding the text as served, not read as a date or a time")]
    DateOrTimeAsServed {
        /// The type.
        entity_type: EntityType,
        /// The attribute or metadata.
        member: NotedMember,
        /// Its type.
        served: AttributeType,
    },
    /// A value holds a key a broker that expands the entity refuses (clause 4.5.1).
    #[display("`{entity_type}`: a value of {member} holds a key a broker would expand; it is written as a JsonProperty")]
    JsonProperty {
        /// The type.
        entity_type: EntityType,
        /// The attribute or metadata.
        member: NotedMember,
    },
    /// Such a value is no object and no array of objects, which no `JsonProperty` carries (clause
    /// 4.5.24.2).
    #[display("`{entity_type}`: a value of {member} holds a key a broker would expand and is no object or array of objects; it is left out")]
    LeftOut {
        /// The type.
        entity_type: EntityType,
        /// The attribute or metadata.
        member: NotedMember,
    },
    /// A name no template can read: it holds a `\` or both quotes.
    #[display("`{entity_type}`: no template can read the name of {member}; it is left out")]
    UnreadableName {
        /// The type.
        entity_type: EntityType,
        /// The attribute or metadata.
        member: NotedMember,
    },
    /// A relationship's target type was taken from its name.
    #[display("`{entity_type}`: {member} is taken to point at `{target}`, by its name; check its object and objectType")]
    TargetGuessed {
        /// The type.
        entity_type: EntityType,
        /// The attribute or metadata.
        member: NotedMember,
        /// The type it points at.
        target: TypeName,
    },
    /// A relationship's target type is unknown.
    #[display("`{entity_type}`: the type {member} points at is unknown; it is written as a Property holding the value as served")]
    TargetUnknown {
        /// The type.
        entity_type: EntityType,
        /// The attribute or metadata.
        member: NotedMember,
    },
    /// A relationship's values are arrays and ids outside the namespace, which no URI template
    /// writes.
    #[display("`{entity_type}`: {member} holds arrays and ids outside the `urn:ngsi-ld:` namespace; it is written as a Property holding the value as served")]
    IdsOutsideNamespace {
        /// The type.
        entity_type: EntityType,
        /// The attribute or metadata.
        member: NotedMember,
    },
    /// A relationship's `objectType` metadata names another type than its name.
    #[display("`{entity_type}`: the objectType metadata of {member} names `{object_type}` and its name `{by_name}`; it points at `{object_type}`")]
    ObjectTypeAgainstName {
        /// The type.
        entity_type: EntityType,
        /// The attribute.
        member: NotedMember,
        /// The type the metadata names.
        object_type: TypeName,
        /// The type the name names.
        by_name: TypeName,
    },
    /// A relationship's `objectType` metadata differs between entities.
    #[display("`{entity_type}`: the objectType metadata of {member} differs between entities; it is not written")]
    ObjectTypeDiffers {
        /// The type.
        entity_type: EntityType,
        /// The attribute.
        member: NotedMember,
    },
    /// A relationship's `objectType` metadata is no type name.
    #[display("`{entity_type}`: the objectType metadata `{served}` of {member} is no type name; it is not written")]
    ObjectTypeIllegal {
        /// The type.
        entity_type: EntityType,
        /// The attribute.
        member: NotedMember,
        /// The value, as served.
        served: String,
    },
    /// Ids of the type are in more than one service path.
    #[display(
        "`{entity_type}`: the id `{id}` is in {}{}; their records merge into one entity, unless the id holds the service path: `{id_form}`",
        listed(paths),
        others(*more)
    )]
    IdInSeveralPaths {
        /// The type.
        entity_type: EntityType,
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
    #[display("`{entity_type}`: the service path `{path}` gives no scope")]
    NoScope {
        /// The type.
        entity_type: EntityType,
        /// The path.
        path: EntityServicePath,
    },
    /// An attribute's time is under `TimeInstant` in some entities and `timestamp` in others.
    #[display("`{entity_type}`: {member} has its time under `TimeInstant` in some entities and `timestamp` in others; observedAt reads either")]
    MixedObservedTimes {
        /// The type.
        entity_type: EntityType,
        /// The attribute.
        member: NotedMember,
    },
    /// An attribute carries both `TimeInstant` and `timestamp`.
    #[display("`{entity_type}`: {member} carries both `TimeInstant` and `timestamp`; observedAt reads `TimeInstant`")]
    BothObservedTimes {
        /// The type.
        entity_type: EntityType,
        /// The attribute.
        member: NotedMember,
    },
    /// A metadata of a location type.
    #[display(
        "`{entity_type}`: {member} is of the type `{served}`, and the record reads a geometry of attributes only; it is written as a sub-Property holding the value as served"
    )]
    LocationMetadata {
        /// The type.
        entity_type: EntityType,
        /// The metadata.
        member: NotedMember,
        /// Its type.
        served: AttributeType,
    },
    /// Smart Data Models of the type's name.
    #[display("`{entity_type}`: Smart Data Models of its name, which dataModel could name: {}", listed(models))]
    DataModels {
        /// The type.
        entity_type: EntityType,
        /// The models, in the catalog's order.
        models: Vec<QualifiedDataModel>,
    },
}

/// `items`, each in backticks, joined by commas, the last by `and`.
fn listed<T: FmtDisplay>(items: &[T]) -> String {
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

#[cfg(test)]
mod tests {
    use crate::scaffold_note::{NotedMember, ScaffoldNote};
    use cassiopeia_mapping::template::TemplateSource;
    use cassiopeia_ngsi_ld::entity::name::NameBuf;
    use cassiopeia_ngsi_v2::{
        attribute_name::AttributeName,
        entity::{entity_id::EntityId, entity_service_path::EntityServicePath, entity_type::EntityType},
        metadata_name::MetadataName,
    };
    use pretty_assertions::assert_eq;

    #[test]
    fn a_note_names_the_type_and_the_member() {
        let note = ScaffoldNote::NameRepaired {
            entity_type: EntityType::from("Device".to_owned()),
            member: NotedMember::Attribute(AttributeName::from("temperature-max".to_owned())),
            written: NameBuf::new("temperature_max").unwrap(),
        };

        assert_eq!(
            note.to_string(),
            "`Device`: `temperature-max` is no NGSI-LD name; it is written as `temperature_max`"
        );
    }

    #[test]
    fn a_metadata_is_named_with_its_attribute() {
        let member = NotedMember::Metadata {
            attribute: AttributeName::from("NO2".to_owned()),
            metadata: MetadataName::from("value".to_owned()),
        };

        assert_eq!(member.to_string(), "the metadata `value` of `NO2`");
    }

    #[test]
    fn a_list_is_joined_and_other_ids_are_counted() {
        let note = ScaffoldNote::IdInSeveralPaths {
            entity_type: EntityType::from("Device".to_owned()),
            id: EntityId::from("d-1".to_owned()),
            paths: vec![EntityServicePath::from("/A".to_owned()), EntityServicePath::from("/B".to_owned())],
            more: 2,
            id_form: TemplateSource::new("x"),
        };

        assert_eq!(
            note.to_string(),
            "`Device`: the id `d-1` is in `/A` and `/B` (and 2 other ids are in several paths); their records merge into one entity, unless the id holds the service path: `x`"
        );
    }
}
