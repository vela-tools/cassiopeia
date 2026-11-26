use crate::{
    attribute_owners::AttributeOwners,
    metadata::EntityMetadata,
    relationships::{InstanceRelationships, NestedRelationships, Relationships},
    resolved_attribute::ResolvedAttribute,
};
use cassiopeia_ngsi_ld::entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri, scope::NgsiLdScope};
use chrono::{DateTime, Utc};
use foldhash::fast::RandomState;
use getset::{Getters, Setters};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

/// An entity's resolved attribute values, keyed by attribute name in declaration order.
///
/// An attribute that resolved to nothing has no entry.
///
/// The keys are attribute names a mapping declared, and every attribute of every record is inserted
/// and then removed here, so the map hashes with `foldhash` rather than the standard library's
/// `SipHash`.
pub type AttributeValues = IndexMap<NameBuf, ResolvedAttribute, RandomState>;

/// The owned constituent parts of an [`Entity`], produced by [`Entity::into_parts`].
///
/// Each field is the [`Entity`] field of the same name.
#[derive(Debug)]
pub struct EntityParts {
    /// The unique identifier of the entity.
    pub id: NgsiLdUri,
    /// The data payload.
    pub data: JsonValue,
    /// The scope of the entity.
    pub scope: Option<NgsiLdScope>,
    /// The entity `expiresAt` (ETSI GS CIM 009 v1.9.1 clause 4.22).
    pub expires_at: Option<DateTime<Utc>>,
    /// Relationships mapped by their attribute name.
    pub relationships: Relationships,
    /// High-level values mapped by their attribute name.
    pub values: Option<AttributeValues>,
    /// Metadata storage for attributes, keyed by attribute name.
    pub metadata: Option<EntityMetadata>,
    /// Per-instance objects of multi-attribute relationships, keyed by attribute name.
    pub instance_relationships: Option<InstanceRelationships>,
    /// Objects of relationships declared as sub-attributes, keyed by their path from the entity.
    pub nested_relationships: Option<NestedRelationships>,
    /// Which carried mapping's declaration each attribute is taken from, when several mappings carry
    /// the entity.
    pub attribute_owners: Option<AttributeOwners>,
}

/// The final intermediate representation of an entity, ready for NGSI-LD serialization once resolved.
#[derive(Debug, Clone, Serialize, Deserialize, Getters, Setters)]
#[getset(get = "pub", set = "pub")]
pub struct Entity {
    /// The unique identifier of the entity.
    id: NgsiLdUri,
    /// The data payload.
    data: JsonValue,
    /// The scope of the entity.
    scope: Option<NgsiLdScope>,
    /// The entity `expiresAt`, the instant after which the entity ceases to hold (ETSI GS CIM 009
    /// v1.9.1 clause 4.22), written as an optional member of the entity (clause 4.5.1).
    expires_at: Option<DateTime<Utc>>,
    /// Relationships mapped by their attribute name.
    relationships: Relationships,
    /// High-level values mapped by their attribute name.
    values: Option<AttributeValues>,
    /// Metadata storage for attributes, keyed by attribute name.
    metadata: Option<EntityMetadata>,
    /// Per-instance objects of a `Relationship` or `ListRelationship` that carries several
    /// `datasetId`-tagged instances (ETSI GS CIM 009 v1.9.1 clause 4.5.5), keyed by attribute name.
    ///
    /// Each attribute's objects are keyed by the declaration index of the instance that minted them,
    /// the same index its per-instance metadata sits at; `None` for the common case of an entity with
    /// no multi-attribute relationships, so a plain entity allocates no map.
    instance_relationships: Option<InstanceRelationships>,
    /// Objects of relationships declared as sub-attributes, keyed by the
    /// [`RelationshipPath`](crate::relationship_path::RelationshipPath) from the
    /// entity to the relationship (a nested relationship, ETSI GS CIM 009 v1.9.1 clause 4.5.2.2 with
    /// 4.5.3).
    ///
    /// Every key here is a multi-segment path; single-segment (top-level) relationships stay in
    /// [`relationships`](Self::relationships). `None` for the common case of an entity with no nested
    /// relationships, so a plain entity allocates no map.
    nested_relationships: Option<NestedRelationships>,
    /// Which carried mapping's declaration each attribute is taken from, when several mappings carry
    /// the entity and may declare one name.
    ///
    /// `None` for the common case of an entity one mapping carries, whose every declaration is the
    /// only one of its name, so a plain entity allocates no record.
    attribute_owners: Option<AttributeOwners>,
}

impl Entity {
    /// Builds an entity from its resolved identity, data, scope, entity `expiresAt`, relationships,
    /// and values.
    ///
    /// Metadata and the attribute owners start empty and are attached later by the extractor stage.
    #[must_use]
    pub const fn new(
        id: NgsiLdUri,
        data: JsonValue,
        scope: Option<NgsiLdScope>,
        expires_at: Option<DateTime<Utc>>,
        relationships: Relationships,
        values: Option<AttributeValues>,
    ) -> Entity {
        Entity {
            id,
            data,
            scope,
            expires_at,
            relationships,
            values,
            metadata: None,
            instance_relationships: None,
            nested_relationships: None,
            attribute_owners: None,
        }
    }

    /// Deconstructs the entity into its owned constituent parts, consuming it.
    #[must_use]
    pub fn into_parts(self) -> EntityParts {
        EntityParts {
            id: self.id,
            data: self.data,
            scope: self.scope,
            expires_at: self.expires_at,
            relationships: self.relationships,
            values: self.values,
            metadata: self.metadata,
            instance_relationships: self.instance_relationships,
            nested_relationships: self.nested_relationships,
            attribute_owners: self.attribute_owners,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        attribute_content::AttributeContent,
        entity::{Entity, EntityParts},
        relationship_path::RelationshipPath,
        resolved_attribute::ResolvedAttribute,
    };
    use cassiopeia_ngsi_ld::{
        entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri},
        value::types::Value as NgsiValue,
    };
    use indexmap::IndexMap;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use vec1::vec1;

    fn urn() -> NgsiLdUri {
        "urn:ngsi-ld:Device:1".parse::<NgsiLdUri>().expect("valid urn")
    }

    #[test]
    fn new_leaves_metadata_and_attribute_owners_empty_and_preserves_the_other_parts() {
        let mut relationships = IndexMap::default();
        relationships.insert(NameBuf::new("refRoad").expect("valid"), vec![urn()]);
        let entity = Entity::new(urn(), json!({"id": "1"}), None, None, relationships.clone(), None);
        assert_eq!(entity.metadata(), &None);
        assert_eq!(entity.relationships(), &relationships);
        let EntityParts {
            id,
            scope,
            expires_at,
            relationships: rels,
            values,
            metadata,
            instance_relationships,
            nested_relationships,
            attribute_owners,
            ..
        } = entity.into_parts();
        assert_eq!(id, urn());
        assert_eq!(scope, None);
        assert_eq!(expires_at, None);
        assert_eq!(rels, relationships);
        assert_eq!(values, None);
        assert_eq!(metadata, None);
        assert_eq!(instance_relationships, None);
        assert_eq!(nested_relationships, None);
        assert_eq!(attribute_owners, None);
    }

    #[test]
    fn set_values_and_metadata_are_reflected_by_the_getters() {
        let mut entity = Entity::new(urn(), json!({}), None, None, IndexMap::default(), None);
        let mut values = IndexMap::default();
        values.insert(
            NameBuf::new("temperature").expect("valid"),
            ResolvedAttribute::Single(AttributeContent::Value(NgsiValue::Boolean(true))),
        );
        entity.set_values(Some(values.clone()));
        assert_eq!(entity.values().as_ref(), Some(&values));
    }

    #[test]
    fn nested_relationships_default_to_none_and_are_reflected_once_set() {
        let mut entity = Entity::new(urn(), json!({}), None, None, IndexMap::default(), None);
        assert_eq!(entity.nested_relationships(), &None);

        let mut nested = IndexMap::default();
        nested.insert(
            RelationshipPath::from_segments(vec1![
                NameBuf::new("directedBy").expect("valid"),
                NameBuf::new("playsCharacter").expect("valid")
            ]),
            vec![urn()],
        );
        entity.set_nested_relationships(Some(nested.clone()));
        assert_eq!(entity.nested_relationships().as_ref(), Some(&nested));
    }
}
