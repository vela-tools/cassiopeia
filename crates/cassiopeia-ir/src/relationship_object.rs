use crate::relationship_key::RelationshipKey;
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
use getset::Getters;
use serde::{Deserialize, Serialize};

/// One object of a relationship the entity of a fragment holds, recorded under the key its
/// relationship stores it by.
#[derive(Debug, Clone, Serialize, Deserialize, Getters, PartialEq, Eq)]
#[getset(get = "pub")]
pub struct RelationshipObject {
    /// Where the entity records the object: the path to the relationship (one segment for a
    /// top-level relationship, several for a nested one, ETSI GS CIM 009 v1.9.1 clause 4.5.2.2 with
    /// 4.5.3), or the instance of a multi-attribute relationship it belongs to (clause 4.5.5).
    key: RelationshipKey,
    /// The entity the relationship points at.
    object: NgsiLdUri,
}

impl RelationshipObject {
    /// The object `object` of the relationship recorded under `key`.
    #[must_use]
    pub const fn new(key: RelationshipKey, object: NgsiLdUri) -> RelationshipObject {
        RelationshipObject { key, object }
    }

    /// The entity the relationship points at, taking it out of the object.
    #[must_use]
    pub fn into_object(self) -> NgsiLdUri {
        self.object
    }

    /// The key the object is recorded under and the entity it points at, taken apart.
    #[must_use]
    pub fn into_parts(self) -> (RelationshipKey, NgsiLdUri) {
        (self.key, self.object)
    }
}

#[cfg(test)]
mod tests {
    use crate::{relationship_key::RelationshipKey, relationship_object::RelationshipObject, relationship_path::RelationshipPath};
    use cassiopeia_ngsi_ld::entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use pretty_assertions::assert_eq;

    #[test]
    fn an_object_keeps_its_key_and_the_entity_it_names() {
        let key = RelationshipKey::Path(RelationshipPath::flat(NameBuf::new("refBuilding").unwrap()));
        let building: NgsiLdUri = "urn:ngsi-ld:Building:B1".parse().unwrap();
        let object = RelationshipObject::new(key.clone(), building.clone());

        assert_eq!(object.key(), &key);
        assert_eq!(object.object(), &building);
    }
}
