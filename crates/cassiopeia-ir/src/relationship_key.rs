use crate::{instance_index::InstanceIndex, path_step::INSTANCE_SEPARATOR, relationship_key_error::RelationshipKeyError, relationship_path::RelationshipPath};
use cassiopeia_ngsi_ld::entity::{dataset_reference::DatasetReference, name::NameBuf};
use derive_more::Display;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// Where a minted relationship object is recorded on the entity that carries the relationship.
///
/// A plain relationship collects every object it mints under its [`RelationshipPath`], one object
/// list per path. A multi-attribute relationship (ETSI GS CIM 009 v1.9.1 clause 4.5.5) is several
/// `datasetId`-tagged instances under one attribute name, so each object is recorded under the
/// instance that minted it instead: the instance boundaries travel with the objects from the expander
/// to the transformer, and no later stage re-derives them from the source record. Instances are only
/// declared on top-level attributes, so an instance key names the attribute itself rather than a
/// path.
///
/// The text form is the store key a relationship store groups objects by: a path in its dotted form
/// (`hasLeadActor.playsCharacter`, or `forecast{urn:ngsi-ld:Dataset:gfs}.measuredBy` beneath the
/// instance a record names by its `datasetId`), or an attribute name and an instance index joined by
/// `#` (`servesAirports#1`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display, Serialize, Deserialize)]
pub enum RelationshipKey {
    /// Every object of the relationship reached by this path.
    #[display("{_0}")]
    Path(RelationshipPath),
    /// The objects one instance of a multi-attribute relationship minted.
    #[display("{attribute}{INSTANCE_SEPARATOR}{index}")]
    Instance {
        /// The top-level attribute declaring the instances.
        attribute: NameBuf,
        /// The instance's position in the attribute's declared `instances`.
        index: InstanceIndex,
    },
}

impl RelationshipKey {
    /// The top-level attribute whose declaration holds the relationship, as the relationship itself
    /// or beneath it, with the instance of the attribute the key names: `None` for an attribute that
    /// declares no instances.
    #[must_use]
    pub fn top_level(&self) -> (&NameBuf, Option<InstanceIndex>) {
        match self {
            RelationshipKey::Path(RelationshipPath::Flat(name)) => (name, None),
            RelationshipKey::Path(RelationshipPath::Nested(steps)) => (steps.first().name(), steps.first().instance()),
            RelationshipKey::Instance { attribute, index } => (attribute, Some(*index)),
        }
    }

    /// The dataset the key names for the instance of the top-level attribute it descends into, when
    /// that declaration is keyed by the `datasetId` each record, or each item, renders.
    #[must_use]
    pub fn top_level_dataset(&self) -> Option<&DatasetReference> {
        match self {
            RelationshipKey::Path(RelationshipPath::Nested(steps)) => steps.first().dataset().as_ref(),
            RelationshipKey::Path(RelationshipPath::Flat(_)) | RelationshipKey::Instance { .. } => None,
        }
    }
}

// `derive_more::FromStr` only derives parsing for newtypes and field-less enums; reading a key back
// means choosing the variant from the text itself, so it is written by hand.
impl FromStr for RelationshipKey {
    type Err = RelationshipKeyError;

    fn from_str(value: &str) -> Result<RelationshipKey, RelationshipKeyError> {
        let path = value.parse::<RelationshipPath>()?;
        // A path of several steps may name instances along the way; only a lone step that names a
        // declared instance, and no dataset, is the key of a multi-attribute relationship's own
        // objects.
        let instance = match &path {
            RelationshipPath::Nested(steps) if steps.len() == 1 && steps.first().dataset().is_none() => steps.first().instance(),
            RelationshipPath::Flat(_) | RelationshipPath::Nested(_) => None,
        };
        Ok(match instance {
            Some(index) => RelationshipKey::Instance {
                attribute: path.into_root(),
                index,
            },
            None => RelationshipKey::Path(path),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        instance_index::InstanceIndex,
        path_step::PathStep,
        relationship_key::RelationshipKey,
        relationship_key_error::RelationshipKeyError,
        relationship_path::RelationshipPath,
    };
    use cassiopeia_ngsi_ld::entity::{dataset_reference::DatasetReference, name::NameBuf};
    use pretty_assertions::assert_eq;
    use vec1::vec1;

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).expect("valid name")
    }

    #[test]
    fn every_key_names_the_top_level_attribute_holding_its_relationship_and_the_instance_it_names() {
        for (key, instance) in [
            ("refRoad", None),
            ("hasLeadActor.playsCharacter", None),
            ("hasLeadActor{urn:ngsi-ld:Dataset:a.b}.playsCharacter", None),
            ("hasLeadActor#1.playsCharacter", Some(InstanceIndex::from(1))),
            ("hasLeadActor#2", Some(InstanceIndex::from(2))),
        ] {
            let parsed = key.parse::<RelationshipKey>().unwrap();
            let expected = if key.starts_with("refRoad") { name("refRoad") } else { name("hasLeadActor") };

            assert_eq!(parsed.top_level(), (&expected, instance), "{key}");
        }
    }

    #[test]
    fn a_flat_path_key_reads_as_its_attribute_name_and_round_trips() {
        let key = RelationshipKey::Path(RelationshipPath::flat(name("refRoad")));

        assert_eq!(key.to_string(), "refRoad");
        assert_eq!("refRoad".parse::<RelationshipKey>().unwrap(), key);
    }

    #[test]
    fn a_nested_path_key_reads_as_its_dotted_path_and_round_trips() {
        let key = RelationshipKey::Path(RelationshipPath::flat(name("hasLeadActor")).push_step(PathStep::new(name("playsCharacter"))));

        assert_eq!(key.to_string(), "hasLeadActor.playsCharacter");
        assert_eq!("hasLeadActor.playsCharacter".parse::<RelationshipKey>().unwrap(), key);
    }

    #[test]
    fn an_instance_key_joins_its_attribute_and_index_and_round_trips() {
        let key = RelationshipKey::Instance {
            attribute: name("servesAirports"),
            index: InstanceIndex::from(1),
        };

        assert_eq!(key.to_string(), "servesAirports#1");
        assert_eq!("servesAirports#1".parse::<RelationshipKey>().unwrap(), key);
    }

    #[test]
    fn a_prefixed_attribute_name_survives_an_instance_key() {
        let key = RelationshipKey::Instance {
            attribute: name("schema:serves"),
            index: InstanceIndex::from(0),
        };

        assert_eq!(key.to_string().parse::<RelationshipKey>().unwrap(), key);
    }

    #[test]
    fn a_path_through_an_instance_is_a_path_key_and_round_trips() {
        let key = RelationshipKey::Path(
            RelationshipPath::from_steps(vec1![PathStep::of_instance(name("forecast"), InstanceIndex::from(1))]).push_step(PathStep::new(name("measuredBy"))),
        );

        assert_eq!(key.to_string(), "forecast#1.measuredBy");
        assert_eq!("forecast#1.measuredBy".parse::<RelationshipKey>().unwrap(), key);
    }

    #[test]
    fn a_path_beneath_a_dataset_s_instance_is_a_path_key_and_round_trips() {
        let dataset = DatasetReference::read("urn:ngsi-ld:Dataset:gfs.v2").unwrap();
        let key = RelationshipKey::Path(
            RelationshipPath::from_steps(vec1![PathStep::of_instance(name("forecast"), InstanceIndex::from(1)).in_dataset(dataset)])
                .push_step(PathStep::new(name("measuredBy"))),
        );

        assert_eq!(key.to_string(), "forecast#1{urn:ngsi-ld:Dataset:gfs.v2}.measuredBy");
        assert_eq!("forecast#1{urn:ngsi-ld:Dataset:gfs.v2}.measuredBy".parse::<RelationshipKey>().unwrap(), key);
    }

    #[test]
    fn an_instance_key_whose_index_is_not_a_count_is_rejected() {
        let error = "servesAirports#first".parse::<RelationshipKey>().unwrap_err();

        assert!(matches!(error, RelationshipKeyError::InstanceIndex { rejected, .. } if &*rejected == "first"));
    }

    #[test]
    fn an_instance_key_whose_attribute_is_not_a_name_is_rejected() {
        let error = "9serves#0".parse::<RelationshipKey>().unwrap_err();

        assert!(matches!(error, RelationshipKeyError::Name(_)));
    }

    #[test]
    fn a_path_key_with_an_illegal_segment_is_rejected() {
        let error = "hasLeadActor.9bad".parse::<RelationshipKey>().unwrap_err();

        assert!(matches!(error, RelationshipKeyError::Name(_)));
    }
}
