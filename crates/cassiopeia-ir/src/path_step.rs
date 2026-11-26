use crate::{instance_index::InstanceIndex, relationship_key_error::RelationshipKeyError};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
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

/// One step of a [`RelationshipPath`](crate::relationship_path::RelationshipPath): the attribute it
/// descends into, and which of its instances, when the attribute is a multi-attribute (ETSI GS CIM
/// 009 v1.9.1 clause 4.5.5).
///
/// The instance keeps the objects of a relationship nested beneath one instance apart from those
/// nested beneath another, since each instance declares its own sub-attributes. A step into an
/// attribute of one instance names no index, so its text form is the attribute name alone.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Getters, CopyGetters)]
pub struct PathStep {
    /// The attribute the step descends into.
    #[getset(get = "pub")]
    name: NameBuf,
    /// The instance of the attribute it descends into, when the attribute has several.
    #[getset(get_copy = "pub")]
    instance: Option<InstanceIndex>,
}

impl PathStep {
    /// The step into the attribute `name`, which has one instance.
    #[must_use]
    pub const fn new(name: NameBuf) -> PathStep {
        PathStep { name, instance: None }
    }

    /// The step into the instance `index` of the multi-attribute `name`.
    #[must_use]
    pub const fn of_instance(name: NameBuf, index: InstanceIndex) -> PathStep {
        PathStep { name, instance: Some(index) }
    }

    /// The attribute the step descends into, given up by the step.
    #[must_use]
    pub fn into_name(self) -> NameBuf {
        self.name
    }
}

// Manual because a step without an instance is written as its name alone, which no derive writes
// for an optional field.
impl Display for PathStep {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        match self.instance {
            None => formatter.write_str(self.name.as_str()),
            Some(index) => write!(formatter, "{}{INSTANCE_SEPARATOR}{index}", self.name),
        }
    }
}

// Manual because the instance is read only when the separator is there, which no derive parses.
impl FromStr for PathStep {
    type Err = RelationshipKeyError;

    fn from_str(value: &str) -> Result<PathStep, RelationshipKeyError> {
        match value.split_once(INSTANCE_SEPARATOR) {
            None => Ok(PathStep::new(NameBuf::new(value)?)),
            Some((name, index)) => Ok(PathStep::of_instance(
                NameBuf::new(name)?,
                index.parse().map_err(|source| RelationshipKeyError::InstanceIndex {
                    rejected: index.into(),
                    source,
                })?,
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{instance_index::InstanceIndex, path_step::PathStep, relationship_key_error::RelationshipKeyError};
    use cassiopeia_ngsi_ld::entity::name::NameBuf;
    use pretty_assertions::assert_eq;

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).unwrap()
    }

    #[test]
    fn a_step_into_one_instance_is_its_name_and_into_an_instance_its_name_and_index() {
        assert_eq!(PathStep::new(name("measuredBy")).to_string(), "measuredBy");
        assert_eq!(PathStep::of_instance(name("forecast"), InstanceIndex::from(1)).to_string(), "forecast#1");
    }

    #[test]
    fn a_step_round_trips_through_its_text_form() {
        for step in [
            PathStep::new(name("schema:serves")),
            PathStep::of_instance(name("forecast"), InstanceIndex::from(2)),
        ] {
            assert_eq!(step.to_string().parse::<PathStep>().unwrap(), step);
        }
    }

    #[test]
    fn a_step_whose_index_is_not_a_count_is_rejected() {
        assert!(matches!(
            "forecast#first".parse::<PathStep>(),
            Err(RelationshipKeyError::InstanceIndex { rejected, .. }) if &*rejected == "first"
        ));
    }
}
