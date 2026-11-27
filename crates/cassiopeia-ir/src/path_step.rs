use crate::{instance_index::InstanceIndex, relationship_key_error::RelationshipKeyError};
use cassiopeia_ngsi_ld::entity::{dataset_reference::DatasetReference, name::NameBuf};
use getset::{CopyGetters, Getters};
use serde::{Deserialize, Serialize};
use std::{
    fmt::{Display, Formatter, Result as FmtResult},
    str::FromStr,
};

/// The separator between an attribute name and an instance index in the text form of a
/// [`PathStep`], and of a [`RelationshipKey`](crate::relationship_key::RelationshipKey) naming an
/// instance.
///
/// A [`NameBuf`]'s grammar (ETSI GS CIM 009 v1.9.1 clause 4.6.2) forbids `#`, so a name and an index
/// joined by it decode back into the very same name and index.
pub(crate) const INSTANCE_SEPARATOR: char = '#';

/// The delimiter that opens the dataset a step names in the text form of a [`PathStep`].
///
/// The dataset is named by `@none` or by a URI, and RFC 3986 admits neither `{` nor `}` in a URI,
/// so the text between [`DATASET_OPEN`] and [`DATASET_CLOSE`] is the dataset's alone, whatever `.`
/// or `#` it holds.
pub(crate) const DATASET_OPEN: char = '{';

/// The delimiter that closes the dataset a step names in the text form of a [`PathStep`] (see
/// [`DATASET_OPEN`]).
pub(crate) const DATASET_CLOSE: char = '}';

/// One step of a [`RelationshipPath`](crate::relationship_path::RelationshipPath): the attribute it
/// descends into, which of its declared instances, when the attribute is a multi-attribute (ETSI GS
/// CIM 009 v1.9.1 clause 4.5.5), and which instance the record named, when the declaration is keyed
/// by the `datasetId` each record renders.
///
/// The instance keeps the objects of a relationship nested beneath one instance apart from those
/// nested beneath another, since each instance declares its own sub-attributes. A declaration keyed
/// by `datasetId` gives one instance per dataset its records name, so a relationship nested beneath
/// it keeps the objects of the records naming each dataset apart too. A step into an attribute of one
/// instance names neither, so its text form is the attribute name alone; a declared instance is
/// written `name#1`, and the dataset a record named `name{urn:ngsi-ld:Dataset:gfs}`, after the index
/// of a declared instance when there is one.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Getters, CopyGetters)]
pub struct PathStep {
    /// The attribute the step descends into.
    #[getset(get = "pub")]
    name: NameBuf,
    /// The instance of the attribute it descends into, when the attribute has several.
    #[getset(get_copy = "pub")]
    instance: Option<InstanceIndex>,
    /// The instance the record named, by the dataset its `datasetId` rendered, when the declaration
    /// is a top-level one keyed by it.
    #[getset(get = "pub")]
    dataset: Option<DatasetReference>,
}

impl PathStep {
    /// The step into the attribute `name`, which has one instance.
    #[must_use]
    pub const fn new(name: NameBuf) -> PathStep {
        PathStep {
            name,
            instance: None,
            dataset: None,
        }
    }

    /// The step into the instance `index` of the multi-attribute `name`.
    #[must_use]
    pub const fn of_instance(name: NameBuf, index: InstanceIndex) -> PathStep {
        PathStep {
            name,
            instance: Some(index),
            dataset: None,
        }
    }

    /// The same step, into the instance the record named by the dataset `dataset`.
    #[must_use]
    pub fn in_dataset(self, dataset: DatasetReference) -> PathStep {
        PathStep {
            dataset: Some(dataset),
            ..self
        }
    }

    /// The step as the mapping declares it, without the dataset a record named.
    #[must_use]
    pub fn declared(&self) -> PathStep {
        PathStep {
            // The declared step is a path of its own, which owns its name.
            name: self.name.clone(),
            instance: self.instance,
            dataset: None,
        }
    }

    /// The attribute the step descends into, given up by the step.
    #[must_use]
    pub fn into_name(self) -> NameBuf {
        self.name
    }
}

// Manual because a step is written as its name followed by the instance and the dataset it names,
// each only when it names one, which no derive writes for optional fields.
impl Display for PathStep {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str(self.name.as_str())?;
        if let Some(index) = self.instance {
            write!(formatter, "{INSTANCE_SEPARATOR}{index}")?;
        }
        if let Some(dataset) = &self.dataset {
            write!(formatter, "{DATASET_OPEN}{}{DATASET_CLOSE}", dataset.as_str())?;
        }
        Ok(())
    }
}

// Manual because the instance and the dataset are read only when their delimiters are there, which
// no derive parses.
impl FromStr for PathStep {
    type Err = RelationshipKeyError;

    fn from_str(value: &str) -> Result<PathStep, RelationshipKeyError> {
        let (declared, dataset) = match value.strip_suffix(DATASET_CLOSE).and_then(|named| named.split_once(DATASET_OPEN)) {
            Some((declared, dataset)) => (
                declared,
                Some(DatasetReference::read(dataset).map_err(|source| RelationshipKeyError::Dataset {
                    rejected: dataset.into(),
                    source,
                })?),
            ),
            None => (value, None),
        };
        let step = match declared.split_once(INSTANCE_SEPARATOR) {
            None => PathStep::new(NameBuf::new(declared)?),
            Some((name, index)) => PathStep::of_instance(
                NameBuf::new(name)?,
                index.parse().map_err(|source| RelationshipKeyError::InstanceIndex {
                    rejected: index.into(),
                    source,
                })?,
            ),
        };
        Ok(match dataset {
            Some(dataset) => step.in_dataset(dataset),
            None => step,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{instance_index::InstanceIndex, path_step::PathStep, relationship_key_error::RelationshipKeyError};
    use cassiopeia_ngsi_ld::entity::{dataset_reference::DatasetReference, name::NameBuf};
    use pretty_assertions::assert_eq;

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).unwrap()
    }

    fn dataset(text: &str) -> DatasetReference {
        DatasetReference::read(text).unwrap()
    }

    #[test]
    fn a_step_into_one_instance_is_its_name_and_into_an_instance_its_name_and_index() {
        assert_eq!(PathStep::new(name("measuredBy")).to_string(), "measuredBy");
        assert_eq!(PathStep::of_instance(name("forecast"), InstanceIndex::from(1)).to_string(), "forecast#1");
    }

    #[test]
    fn a_step_into_the_instance_of_a_dataset_names_the_dataset_after_any_index() {
        assert_eq!(
            PathStep::new(name("forecast")).in_dataset(dataset("urn:ngsi-ld:Dataset:gfs")).to_string(),
            "forecast{urn:ngsi-ld:Dataset:gfs}"
        );
        assert_eq!(
            PathStep::of_instance(name("forecast"), InstanceIndex::from(1))
                .in_dataset(DatasetReference::Default)
                .to_string(),
            "forecast#1{@none}"
        );
    }

    #[test]
    fn a_step_round_trips_through_its_text_form() {
        for step in [
            PathStep::new(name("schema:serves")),
            PathStep::of_instance(name("forecast"), InstanceIndex::from(2)),
            PathStep::new(name("forecast")).in_dataset(DatasetReference::Default),
            // A dataset's URI may hold the separators of a path and of a step.
            PathStep::of_instance(name("forecast"), InstanceIndex::from(0)).in_dataset(dataset("https://example.org/a.b/c#d")),
        ] {
            assert_eq!(step.to_string().parse::<PathStep>().unwrap(), step);
        }
    }

    #[test]
    fn a_declared_step_names_no_dataset() {
        let step = PathStep::of_instance(name("forecast"), InstanceIndex::from(1));

        assert_eq!(step.clone().in_dataset(dataset("urn:ngsi-ld:Dataset:gfs")).declared(), step);
    }

    #[test]
    fn a_step_whose_index_is_not_a_count_is_rejected() {
        assert!(matches!(
            "forecast#first".parse::<PathStep>(),
            Err(RelationshipKeyError::InstanceIndex { rejected, .. }) if &*rejected == "first"
        ));
    }

    #[test]
    fn a_step_whose_dataset_is_neither_none_nor_a_uri_is_rejected() {
        assert!(matches!(
            "forecast{gfs model}".parse::<PathStep>(),
            Err(RelationshipKeyError::Dataset { rejected, .. }) if &*rejected == "gfs model"
        ));
    }

    #[test]
    fn a_step_with_an_unclosed_dataset_is_rejected() {
        assert!(matches!(
            "forecast{urn:ngsi-ld:Dataset:gfs".parse::<PathStep>(),
            Err(RelationshipKeyError::Name(_))
        ));
    }
}
