use crate::{
    relationship_key::RelationshipKey,
    relationship_path::RelationshipPath,
    relationships::{InstanceRelationships, NestedRelationships, Relationships},
};
use cassiopeia_ngsi_ld::entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri};
use getset::Getters;

/// Every relationship object minted for one entity, split by where each was recorded.
///
/// The three maps are filled from the same stored links and always travel together from assembly to
/// extraction; which map an object lands in is decided by the key it was minted under, never by
/// re-reading the source record.
#[derive(Debug, Clone, Default, PartialEq, Eq, Getters)]
#[getset(get = "pub")]
pub struct EntityRelationships {
    /// Top-level relationship objects, keyed by attribute name.
    top_level: Relationships,
    /// Nested relationship objects, keyed by their path from the entity, and the objects of a
    /// top-level relationship keyed by the `datasetId` each record renders, keyed by the dataset
    /// they were minted for; `None` when the entity has none (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2
    /// with 4.5.3, and clause 4.5.5).
    nested: Option<NestedRelationships>,
    /// Multi-attribute relationship objects, grouped per instance; `None` when the entity has none
    /// (clause 4.5.5).
    instances: Option<InstanceRelationships>,
}

/// The owned constituent parts of an [`EntityRelationships`], produced by
/// [`EntityRelationships::into_parts`].
///
/// Each field is the [`EntityRelationships`] field of the same name.
#[derive(Debug)]
pub struct EntityRelationshipsParts {
    /// Top-level relationship objects, keyed by attribute name.
    pub top_level: Relationships,
    /// Nested relationship objects, keyed by their path from the entity; `None` when the entity has
    /// none (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2 with 4.5.3).
    pub nested: Option<NestedRelationships>,
    /// Multi-attribute relationship objects, grouped per instance; `None` when the entity has none
    /// (clause 4.5.5).
    pub instances: Option<InstanceRelationships>,
}

impl EntityRelationships {
    /// Gathers an entity's top-level, nested, and per-instance relationship objects.
    #[must_use]
    pub const fn new(top_level: Relationships, nested: Option<NestedRelationships>, instances: Option<InstanceRelationships>) -> EntityRelationships {
        EntityRelationships { top_level, nested, instances }
    }

    /// Whether the top-level attribute `name` carries at least one object, either directly or through
    /// one of its instances.
    #[must_use]
    pub fn has_objects(&self, name: &NameBuf) -> bool {
        self.top_level.get(name).is_some_and(|objects| !objects.is_empty())
            || self
                .instances
                .as_ref()
                .and_then(|instances| instances.get(name))
                .is_some_and(|per_instance| per_instance.values().any(|objects| !objects.is_empty()))
    }

    /// Drops every object recorded directly under the top-level attribute `name` or under one of its
    /// instances.
    pub fn remove_attribute(&mut self, name: &NameBuf) {
        self.top_level.shift_remove(name);
        if let Some(instances) = &mut self.instances {
            instances.shift_remove(name);
        }
    }

    /// Deconstructs the relationships into their owned maps, consuming them.
    #[must_use]
    pub fn into_parts(self) -> EntityRelationshipsParts {
        EntityRelationshipsParts {
            top_level: self.top_level,
            nested: self.nested,
            instances: self.instances,
        }
    }
}

// Manual because each key decides which of the three maps its objects land in, which no derive
// chooses.
impl FromIterator<(RelationshipKey, Vec<NgsiLdUri>)> for EntityRelationships {
    /// Splits the objects each relationship key gives by the key they were minted under: top-level
    /// objects by attribute name, nested objects by path, and the objects of a multi-attribute
    /// relationship by the instance that minted them (ETSI GS CIM 009 v1.9.1 clause 4.5.5). A map
    /// holding nothing is left out.
    fn from_iter<T: IntoIterator<Item = (RelationshipKey, Vec<NgsiLdUri>)>>(keyed: T) -> EntityRelationships {
        let mut top_level = Relationships::default();
        let mut nested = NestedRelationships::default();
        let mut instances = InstanceRelationships::default();
        for (key, objects) in keyed {
            match key {
                RelationshipKey::Path(RelationshipPath::Flat(name)) => {
                    top_level.insert(name, objects);
                }
                RelationshipKey::Path(path @ RelationshipPath::Nested(_)) => {
                    nested.insert(path, objects);
                }
                RelationshipKey::Instance { attribute, index } => {
                    instances.entry(attribute).or_default().insert(index, objects);
                }
            }
        }
        EntityRelationships::new(top_level, (!nested.is_empty()).then_some(nested), (!instances.is_empty()).then_some(instances))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        entity_relationships::{EntityRelationships, EntityRelationshipsParts},
        instance_index::InstanceIndex,
        path_step::PathStep,
        relationship_key::RelationshipKey,
        relationship_path::RelationshipPath,
        relationships::{InstanceObjects, InstanceRelationships, NestedRelationships, Relationships},
    };
    use cassiopeia_ngsi_ld::entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use pretty_assertions::assert_eq;

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).expect("valid name")
    }

    fn urn(value: &str) -> NgsiLdUri {
        value.parse().expect("valid urn")
    }

    fn with_instance_objects() -> EntityRelationships {
        let mut top_level = Relationships::default();
        top_level.insert(name("refRoad"), vec![urn("urn:ngsi-ld:Road:1")]);
        let mut instances = InstanceRelationships::default();
        instances.insert(
            name("servesAirports"),
            InstanceObjects::from([(InstanceIndex::from(1), vec![urn("urn:ngsi-ld:Airport:340")])]),
        );
        EntityRelationships::new(top_level, None, Some(instances))
    }

    #[test]
    fn an_attribute_has_objects_whether_recorded_directly_or_per_instance() {
        let relationships = with_instance_objects();

        assert!(relationships.has_objects(&name("refRoad")));
        assert!(relationships.has_objects(&name("servesAirports")));
        assert!(!relationships.has_objects(&name("operatedBy")));
    }

    #[test]
    fn an_attribute_with_only_empty_object_lists_has_no_objects() {
        let mut top_level = Relationships::default();
        top_level.insert(name("refRoad"), Vec::new());
        let relationships = EntityRelationships::new(top_level, None, None);

        assert!(!relationships.has_objects(&name("refRoad")));
    }

    #[test]
    fn removing_an_attribute_drops_its_direct_and_its_instance_objects() {
        let mut relationships = with_instance_objects();

        relationships.remove_attribute(&name("servesAirports"));
        relationships.remove_attribute(&name("refRoad"));

        assert!(!relationships.has_objects(&name("servesAirports")));
        assert!(!relationships.has_objects(&name("refRoad")));
    }

    #[test]
    fn keyed_objects_are_split_into_the_map_each_key_records_them_in() {
        let nested_path = RelationshipPath::flat(name("hasLeadActor")).push_step(PathStep::new(name("playsCharacter")));
        let relationships: EntityRelationships = [
            (RelationshipKey::Path(RelationshipPath::flat(name("refRoad"))), vec![urn("urn:ngsi-ld:Road:1")]),
            (RelationshipKey::Path(nested_path.clone()), vec![urn("urn:ngsi-ld:Character:C1")]),
            (
                RelationshipKey::Instance {
                    attribute: name("servesAirports"),
                    index: InstanceIndex::from(1),
                },
                vec![urn("urn:ngsi-ld:Airport:340")],
            ),
        ]
        .into_iter()
        .collect();

        let mut nested = NestedRelationships::default();
        nested.insert(nested_path, vec![urn("urn:ngsi-ld:Character:C1")]);
        let EntityRelationships { top_level, instances, .. } = with_instance_objects();
        assert_eq!(relationships, EntityRelationships::new(top_level, Some(nested), instances));
    }

    #[test]
    fn keys_that_give_no_nested_or_instance_objects_leave_those_maps_out() {
        let relationships: EntityRelationships = [(RelationshipKey::Path(RelationshipPath::flat(name("refRoad"))), vec![urn("urn:ngsi-ld:Road:1")])]
            .into_iter()
            .collect();

        assert_eq!((relationships.nested(), relationships.instances()), (&None, &None));
    }

    #[test]
    fn into_parts_returns_every_map() {
        let EntityRelationshipsParts { top_level, nested, instances } = with_instance_objects().into_parts();

        assert_eq!(top_level.len(), 1);
        assert_eq!(nested, None);
        assert_eq!(instances.map(|instances| instances.len()), Some(1));
    }
}
