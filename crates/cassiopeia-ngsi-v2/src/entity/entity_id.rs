use derive_more::{Display, From, Into};
use serde::{Deserialize, Serialize};

/// The id of an entity, as the broker serves it.
///
/// A broker tells entities apart, inside a tenant, by id, type and service path together, so the id
/// alone names an entity only beside its type. It is any text: NGSI-v2 restricts the characters a
/// client may write in one, but an id a broker serves is kept as served.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Display, From, Into, Serialize, Deserialize)]
pub struct EntityId(String);

#[cfg(test)]
mod tests {
    use crate::entity::entity_id::EntityId;
    use pretty_assertions::assert_eq;

    #[test]
    fn an_id_displays_as_served() {
        for text in ["Madrid-28079004", "urn:ngsi-ld:Device:d-18", "Zone 11", ""] {
            assert_eq!(EntityId::from(text.to_owned()).to_string(), text);
        }
    }

    #[test]
    fn an_id_is_the_text_it_was_made_from() {
        let id = EntityId::from("d-17".to_owned());

        assert_eq!(String::from(id.clone()), "d-17");
        assert!(id != EntityId::from("D-17".to_owned()), "ids are case-sensitive");
    }
}
