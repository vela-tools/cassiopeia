use crate::{attribute_name::AttributeName, attribute_type::AttributeType, entity::entity_type::EntityType};
use getset::{CopyGetters, Getters};
use serde::Deserialize;
use std::collections::BTreeMap;

/// One entity type a broker holds, as it lists it: the type, the number of its entities in the
/// tenant and the service paths the request named, and the types found under each of its attribute
/// names.
#[derive(Debug, Clone, PartialEq, Eq, Getters, CopyGetters, Deserialize)]
#[serde(from = "ServedType")]
pub struct ListedType {
    /// The entity type.
    #[getset(get = "pub")]
    entity_type: EntityType,
    /// How many entities of the type the broker counts.
    #[getset(get_copy = "pub")]
    count: u64,
    /// The attributes found on entities of the type, by name.
    #[getset(get = "pub")]
    attributes: Vec<ListedAttribute>,
}

/// One attribute name a listed entity type carries, and every type the broker found under it.
#[derive(Debug, Clone, PartialEq, Eq, Getters)]
#[getset(get = "pub")]
pub struct ListedAttribute {
    /// The attribute's name.
    name: AttributeName,
    /// The types found under the name, in the broker's order.
    types: Vec<AttributeType>,
}

/// An entry of the list as a broker serves it, such as
/// `{"type": "Bus", "attrs": {"level": {"types": ["Number"]}}, "count": 2}` (Orion's API
/// specification, Orion 4.7.0, "List Entity Types").
#[derive(Deserialize)]
struct ServedType {
    /// The entity type.
    #[serde(rename = "type")]
    entity_type: EntityType,
    /// The attributes, each by its name.
    attrs: BTreeMap<AttributeName, ServedAttribute>,
    /// How many entities of the type the broker counts.
    count: u64,
}

/// An attribute of an entry as a broker serves it.
#[derive(Deserialize)]
struct ServedAttribute {
    /// The types found under the attribute's name.
    types: Vec<AttributeType>,
}

impl ListedType {
    /// Consumes the listed type and returns the type, the number of its entities the broker counts,
    /// and its attributes, sorted by name.
    #[must_use]
    pub fn into_parts(self) -> (EntityType, u64, Vec<ListedAttribute>) {
        (self.entity_type, self.count, self.attributes)
    }
}

impl ListedAttribute {
    /// Consumes the listed attribute and returns its name and the types found under it, in the
    /// broker's order.
    #[must_use]
    pub fn into_parts(self) -> (AttributeName, Vec<AttributeType>) {
        (self.name, self.types)
    }
}

// Not derivable: the served attributes are a map, while a listed type keeps a list of them.
impl From<ServedType> for ListedType {
    fn from(served: ServedType) -> ListedType {
        ListedType {
            entity_type: served.entity_type,
            count: served.count,
            attributes: served
                .attrs
                .into_iter()
                .map(|(name, attribute)| ListedAttribute { name, types: attribute.types })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        attribute_name::AttributeName,
        attribute_type::AttributeType,
        entity::entity_type::EntityType,
        types_listing::listed_type::{ListedAttribute, ListedType},
    };
    use pretty_assertions::assert_eq;

    #[test]
    fn an_entry_is_read_with_its_count_and_its_attributes_by_name() {
        let listed: ListedType = serde_json::from_str(
            r#"{"type": "AirQualityObserved", "attrs": {"location": {"types": ["geo:json", "geo:point"]}, "NO2": {"types": ["Number"]}}, "count": 12}"#,
        )
        .unwrap();

        assert_eq!(listed.entity_type(), &EntityType::from("AirQualityObserved".to_owned()));
        assert_eq!(listed.count(), 12);
        assert_eq!(
            listed
                .attributes()
                .iter()
                .map(|attribute| (
                    attribute.name().as_str(),
                    attribute.types().iter().map(AttributeType::as_str).collect::<Vec<_>>()
                ))
                .collect::<Vec<_>>(),
            [("NO2", vec!["Number"]), ("location", vec!["geo:json", "geo:point"])]
        );
    }

    #[test]
    fn the_types_of_an_attribute_keep_the_broker_s_order() {
        let listed: ListedType = serde_json::from_str(r#"{"type": "T", "attrs": {"a": {"types": ["Text", "Number"]}}, "count": 1}"#).unwrap();

        assert_eq!(
            listed.attributes()[0].types(),
            &[AttributeType::from("Text".to_owned()), AttributeType::from("Number".to_owned())]
        );
        assert_eq!(listed.attributes()[0].name(), &AttributeName::from("a".to_owned()));
    }

    #[test]
    fn a_listed_type_parts_with_its_type_count_and_attributes() {
        let listed: ListedType = serde_json::from_str(r#"{"type": "T", "attrs": {"b": {"types": ["Text"]}, "a": {"types": ["Number"]}}, "count": 3}"#).unwrap();

        let (entity_type, count, attributes) = listed.into_parts();

        assert_eq!((entity_type.as_str(), count), ("T", 3));
        assert_eq!(
            attributes.into_iter().map(ListedAttribute::into_parts).collect::<Vec<_>>(),
            [
                (AttributeName::from("a".to_owned()), vec![AttributeType::from("Number".to_owned())]),
                (AttributeName::from("b".to_owned()), vec![AttributeType::from("Text".to_owned())]),
            ]
        );
    }

    #[test]
    fn a_type_without_attributes_lists_none() {
        let listed: ListedType = serde_json::from_str(r#"{"type": "Marker", "attrs": {}, "count": 1}"#).unwrap();

        assert_eq!(listed.attributes(), &[]);
    }
}
