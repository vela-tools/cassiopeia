use derive_more::{Display, From, Into};
use serde::Deserialize;

/// The type of an attribute, as the broker serves it, such as `Number`, `geo:json` or
/// `Relationship`.
///
/// NGSI-v2 gives an attribute's type no fixed set of values: a client may write any type, and a broker
/// reports, for each attribute name of an entity type, every type it found under it. A type a broker
/// serves is kept as served, in the case it was written in.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display, From, Into, Deserialize)]
pub struct AttributeType(String);

impl AttributeType {
    /// The type as served.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute_type::AttributeType;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_type_is_kept_as_served() {
        for text in ["Number", "geo:json", "relationship", "Road Type", ""] {
            assert_eq!(AttributeType::from(text.to_owned()).as_str(), text);
            assert_eq!(AttributeType::from(text.to_owned()).to_string(), text);
        }
    }

    #[test]
    fn a_type_is_read_from_a_json_string() {
        assert_eq!(
            serde_json::from_str::<AttributeType>(r#""geo:point""#).unwrap(),
            AttributeType::from("geo:point".to_owned())
        );
    }
}
