use derive_more::{Display, From, Into};
use serde::{Deserialize, Serialize};

/// The type of an entity, as the broker serves it.
///
/// A broker tells entities apart, inside a tenant, by id, type and service path together. The type is
/// any text: NGSI-v2 restricts the characters a client may write in one, but a type a broker serves is
/// kept as served, and is the collection its entity's record is routed by.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Display, From, Into, Serialize, Deserialize)]
pub struct EntityType(String);

impl EntityType {
    /// The type as served.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::entity_type::EntityType;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_type_displays_as_served() {
        for text in ["AirQualityObserved", "Device", "Road Segment", ""] {
            assert_eq!(EntityType::from(text.to_owned()).to_string(), text);
        }
    }

    #[test]
    fn a_type_is_the_text_it_was_made_from() {
        let kind = EntityType::from("Device".to_owned());

        assert_eq!(String::from(kind.clone()), "Device");
        assert_eq!(kind.as_str(), "Device");
        assert!(kind != EntityType::from("device".to_owned()), "types are case-sensitive");
    }
}
