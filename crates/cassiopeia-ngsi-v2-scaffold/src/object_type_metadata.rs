use cassiopeia_ngsi_ld::entity::type_name::TypeName;
use serde_json::Value;
use std::mem;

/// The metadata Lepus keeps a Relationship's target type under, as the `objectType` of the
/// NGSI-LD Relationship it stores (ETSI GS CIM 009 v1.9.1 clause 4.5.3.2).
pub(crate) const OBJECT_TYPE: &str = "objectType";

/// What the `objectType` metadata of a relationship named across the entities of a type.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ObjectTypeMetadata {
    /// No entity carried a value of it.
    #[default]
    Absent,
    /// Every value of it named this type.
    One(TypeName),
    /// Its values named more than one type.
    Differs,
    /// A value of it was no type name, written as served, such as `Room-1`.
    Illegal(String),
}

impl ObjectTypeMetadata {
    /// Adds one value of the metadata. A value that is no type name stays reported over values that
    /// differ, since it is the first thing to correct.
    pub(crate) fn observe(&mut self, value: &Value) {
        let read = value.as_str().and_then(|text| TypeName::new(text).ok());
        *self = match (mem::take(self), read) {
            (illegal @ ObjectTypeMetadata::Illegal(_), Some(_) | None) => illegal,
            (ObjectTypeMetadata::Absent | ObjectTypeMetadata::One(_) | ObjectTypeMetadata::Differs, None) => {
                // The note quotes the value as it was served.
                ObjectTypeMetadata::Illegal(value.as_str().map_or_else(|| value.to_string(), str::to_owned))
            }
            (ObjectTypeMetadata::Absent, Some(named)) => ObjectTypeMetadata::One(named),
            (ObjectTypeMetadata::One(held), Some(named)) if held == named => ObjectTypeMetadata::One(held),
            (ObjectTypeMetadata::One(_) | ObjectTypeMetadata::Differs, Some(_)) => ObjectTypeMetadata::Differs,
        };
    }
}

#[cfg(test)]
mod tests {
    use crate::object_type_metadata::ObjectTypeMetadata;
    use cassiopeia_ngsi_ld::entity::type_name::TypeName;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    fn observed(values: &[Value]) -> ObjectTypeMetadata {
        let mut metadata = ObjectTypeMetadata::default();
        for value in values {
            metadata.observe(value);
        }
        metadata
    }

    #[test]
    fn one_type_in_every_value_names_it() {
        assert_eq!(
            observed(&[json!("Device"), json!("Device")]),
            ObjectTypeMetadata::One(TypeName::new("Device").unwrap())
        );
        assert_eq!(
            observed(&[json!("urn:phenomenon:temperature")]),
            ObjectTypeMetadata::One(TypeName::new("urn:phenomenon:temperature").unwrap())
        );
    }

    #[test]
    fn types_that_differ_name_none() {
        assert_eq!(observed(&[json!("Sensor"), json!("Gauge")]), ObjectTypeMetadata::Differs);
    }

    #[test]
    fn a_value_that_is_no_type_name_is_kept_as_served() {
        assert_eq!(observed(&[json!("Room-1")]), ObjectTypeMetadata::Illegal("Room-1".to_owned()));
        assert_eq!(
            observed(&[json!("Sensor"), json!(5), json!("Gauge")]),
            ObjectTypeMetadata::Illegal("5".to_owned())
        );
    }
}
