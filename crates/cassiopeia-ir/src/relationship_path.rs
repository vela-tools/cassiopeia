use crate::{
    instance_index::InstanceIndex,
    path_step::{DATASET_CLOSE, DATASET_OPEN, PathStep},
    relationship_key_error::RelationshipKeyError,
};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use serde::{Deserialize, Serialize};
use std::{
    fmt::{Display, Formatter, Result as FmtResult, Write},
    str::FromStr,
};
use vec1::Vec1;

/// The separator between path steps in a [`RelationshipPath`]'s dotted string form.
///
/// A [`NameBuf`]'s grammar (ETSI GS CIM 009 v1.9.1 clause 4.6.2) forbids `.`, and a `.` inside the
/// delimiters around the dataset a step names belongs to the dataset, so a path encoded by joining
/// its steps with `.` decodes back into the very same steps without ambiguity.
pub(crate) const SEGMENT_SEPARATOR: char = '.';

/// The path from an entity to one of its relationship objects, named by the attribute names it
/// descends through.
///
/// A top-level relationship is reached by a single attribute name: a one-step path such as
/// `directedBy`. A relationship declared as a sub-attribute of another attribute is reached by
/// descending into that attribute, so it carries a multi-step path such as
/// `directedBy.playsCharacter` (a relationship carried by a relationship, ETSI GS CIM 009 v1.9.1
/// clause 4.5.2.2 with 4.5.3). A step into a multi-attribute names the instance it descends into, as
/// in `forecast#1.measuredBy`, since each instance declares its own sub-attributes (clause 4.5.5), and
/// a step into a declaration keyed by the `datasetId` each record renders names the dataset the
/// record named, as in `forecast{urn:ngsi-ld:Dataset:gfs}.measuredBy`. The single-step
/// [`RelationshipPath::Flat`] case is stored as a bare [`NameBuf`], so the overwhelmingly common
/// top-level relationship carries no extra allocation over the name itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RelationshipPath {
    /// A top-level relationship, reached by one attribute name.
    Flat(NameBuf),
    /// A nested relationship, reached by descending through two or more steps, or through one into
    /// an instance or a dataset's instance.
    Nested(Vec1<PathStep>),
}

impl RelationshipPath {
    /// The path of the top-level relationship `name`.
    #[must_use]
    pub const fn flat(name: NameBuf) -> RelationshipPath {
        RelationshipPath::Flat(name)
    }

    /// The path through `segments`, attribute names of one instance each, collapsed to a flat path
    /// when there is only one.
    #[must_use]
    pub fn from_segments(segments: Vec1<NameBuf>) -> RelationshipPath {
        RelationshipPath::from_steps(segments.mapped(PathStep::new))
    }

    /// The path through `steps`, collapsed to a flat path when there is only one and it names
    /// neither an instance nor a dataset.
    #[must_use]
    pub fn from_steps(steps: Vec1<PathStep>) -> RelationshipPath {
        if steps.len() == 1 && steps.first().instance().is_none() && steps.first().dataset().is_none() {
            let (only, _) = steps.split_off_first();
            RelationshipPath::Flat(only.into_name())
        } else {
            RelationshipPath::Nested(steps)
        }
    }

    /// The top-level attribute the path starts at.
    #[must_use]
    pub fn root(&self) -> &NameBuf {
        match self {
            RelationshipPath::Flat(name) => name,
            RelationshipPath::Nested(steps) => steps.first().name(),
        }
    }

    /// The top-level attribute the path starts at, given up by the path.
    #[must_use]
    pub fn into_root(self) -> NameBuf {
        match self {
            RelationshipPath::Flat(name) => name,
            RelationshipPath::Nested(steps) => steps.split_off_first().0.into_name(),
        }
    }

    /// Whether the path is a top-level relationship's.
    #[must_use]
    pub const fn is_flat(&self) -> bool {
        matches!(self, RelationshipPath::Flat(_))
    }

    /// The path one step beneath this one, into the attribute `name` of one instance.
    #[must_use]
    pub fn push(&self, name: NameBuf) -> RelationshipPath {
        self.then(PathStep::new(name))
    }

    /// The path one step beneath this one, into the instance `index` of the multi-attribute `name`.
    #[must_use]
    pub fn push_instance(&self, name: NameBuf, index: InstanceIndex) -> RelationshipPath {
        self.then(PathStep::of_instance(name, index))
    }

    /// The path as the mapping declares it, without the dataset a record named for the instance it
    /// descends into.
    #[must_use]
    pub fn declared(&self) -> RelationshipPath {
        match self {
            // The declared path is one of its own, which owns its name.
            RelationshipPath::Flat(name) => RelationshipPath::Flat(name.clone()),
            RelationshipPath::Nested(steps) => RelationshipPath::from_steps(steps.mapped_ref(PathStep::declared)),
        }
    }

    /// The steps of the path, in order.
    #[must_use]
    pub fn steps(&self) -> Vec1<PathStep> {
        // Each caller owns the steps it extends, which the path keeps its own copy of.
        match self {
            RelationshipPath::Flat(name) => Vec1::new(PathStep::new(name.clone())),
            RelationshipPath::Nested(steps) => steps.clone(),
        }
    }

    /// The path `step` beneath this one.
    fn then(&self, step: PathStep) -> RelationshipPath {
        let mut steps = self.steps();
        steps.push(step);
        RelationshipPath::from_steps(steps)
    }
}

// Manual because the steps are joined by dots, which no derive writes for a list.
impl Display for RelationshipPath {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        match self {
            RelationshipPath::Flat(name) => formatter.write_str(name.as_str()),
            RelationshipPath::Nested(steps) => {
                write!(formatter, "{}", steps.first())?;
                for step in steps.iter().skip(1) {
                    formatter.write_char(SEGMENT_SEPARATOR)?;
                    write!(formatter, "{step}")?;
                }
                Ok(())
            }
        }
    }
}

// Manual because each step is read from its own part of the dotted text, which no derive splits.
impl FromStr for RelationshipPath {
    type Err = RelationshipKeyError;

    fn from_str(value: &str) -> Result<RelationshipPath, RelationshipKeyError> {
        let mut parts = step_texts(value);
        let first = parts.next().unwrap_or_default().parse::<PathStep>()?;
        let mut steps = Vec1::new(first);
        for part in parts {
            steps.push(part.parse::<PathStep>()?);
        }
        Ok(RelationshipPath::from_steps(steps))
    }
}

/// The text of each step of the dotted text form `value`, in order: the parts between the
/// separators that stand outside the delimiters around a dataset, whose URI may hold a `.` of its
/// own.
fn step_texts(value: &str) -> impl Iterator<Item = &str> {
    let mut in_dataset = false;
    value.split(move |character: char| {
        if character == DATASET_OPEN {
            in_dataset = true;
        } else if character == DATASET_CLOSE {
            in_dataset = false;
        }
        character == SEGMENT_SEPARATOR && !in_dataset
    })
}

#[cfg(test)]
mod tests {
    use crate::{instance_index::InstanceIndex, path_step::PathStep, relationship_path::RelationshipPath};
    use cassiopeia_ngsi_ld::entity::{dataset_reference::DatasetReference, name::NameBuf};
    use pretty_assertions::assert_eq;
    use vec1::vec1;

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).expect("valid name")
    }

    #[test]
    fn a_single_segment_path_is_flat() {
        let path = RelationshipPath::flat(name("directedBy"));

        assert!(path.is_flat());
        assert_eq!(path.root(), &name("directedBy"));
        assert_eq!(path.to_string(), "directedBy");
    }

    #[test]
    fn from_segments_collapses_one_segment_to_flat() {
        let path = RelationshipPath::from_segments(vec1![name("directedBy")]);

        assert!(path.is_flat());
    }

    #[test]
    fn a_multi_segment_path_is_nested_and_joins_with_dots() {
        let path = RelationshipPath::from_segments(vec1![name("directedBy"), name("playsCharacter")]);

        assert!(!path.is_flat());
        assert_eq!(path.root(), &name("directedBy"));
        assert_eq!(path.to_string(), "directedBy.playsCharacter");
    }

    #[test]
    fn push_extends_a_flat_path_into_a_nested_one() {
        let path = RelationshipPath::flat(name("directedBy")).push(name("playsCharacter"));

        assert_eq!(path.to_string(), "directedBy.playsCharacter");
    }

    #[test]
    fn a_step_into_an_instance_is_nested_even_alone_and_names_its_index() {
        let alone = RelationshipPath::from_steps(vec1![PathStep::of_instance(name("forecast"), InstanceIndex::from(1))]);
        let beneath = alone.push(name("measuredBy")).push_instance(name("source"), InstanceIndex::from(0));

        assert!(!alone.is_flat());
        assert_eq!(beneath.root(), &name("forecast"));
        assert_eq!(beneath.clone().into_root(), name("forecast"));
        assert_eq!(beneath.to_string(), "forecast#1.measuredBy.source#0");
        assert_ne!(
            RelationshipPath::flat(name("forecast")).push(name("measuredBy")),
            RelationshipPath::from_steps(vec1![PathStep::of_instance(name("forecast"), InstanceIndex::from(0))]).push(name("measuredBy"))
        );
    }

    #[test]
    fn a_flat_path_round_trips_through_its_string_form() {
        let path: RelationshipPath = "directedBy".parse().expect("parses");

        assert_eq!(path, RelationshipPath::flat(name("directedBy")));
    }

    #[test]
    fn a_nested_path_round_trips_through_its_string_form() {
        for text in ["hasLeadActor.playsCharacter.locatedIn", "forecast#1.measuredBy"] {
            let path: RelationshipPath = text.parse().expect("parses");

            assert_eq!(path.to_string(), text);
        }
        assert_eq!(
            "hasLeadActor.playsCharacter.locatedIn".parse::<RelationshipPath>().unwrap(),
            RelationshipPath::from_segments(vec1![name("hasLeadActor"), name("playsCharacter"), name("locatedIn")])
        );
    }

    #[test]
    fn a_segment_that_is_not_a_valid_name_is_rejected() {
        assert!("hasLeadActor.9bad".parse::<RelationshipPath>().is_err());
    }

    /// The step into the instance of `forecast` the dataset `dataset` names.
    fn into_dataset(dataset: &str) -> PathStep {
        PathStep::new(name("forecast")).in_dataset(DatasetReference::read(dataset).unwrap())
    }

    #[test]
    fn a_step_into_a_dataset_s_instance_is_nested_even_alone_and_apart_from_the_declared_step() {
        let alone = RelationshipPath::from_steps(vec1![into_dataset("urn:ngsi-ld:Dataset:gfs")]);

        assert!(!alone.is_flat());
        assert_eq!(alone.root(), &name("forecast"));
        assert_ne!(
            alone.push(name("measuredBy")),
            RelationshipPath::flat(name("forecast")).push(name("measuredBy"))
        );
        assert_ne!(
            alone.push(name("measuredBy")),
            RelationshipPath::from_steps(vec1![into_dataset("urn:ngsi-ld:Dataset:ecmwf")]).push(name("measuredBy"))
        );
    }

    #[test]
    fn a_path_through_a_dataset_whose_uri_holds_dots_round_trips_through_its_string_form() {
        let path = RelationshipPath::from_steps(vec1![into_dataset("https://example.org/a.b/c#d")])
            .push(name("measuredBy"))
            .push_instance(name("source"), InstanceIndex::from(1));

        assert_eq!(path.to_string(), "forecast{https://example.org/a.b/c#d}.measuredBy.source#1");
        assert_eq!(path.to_string().parse::<RelationshipPath>().unwrap(), path);
    }

    #[test]
    fn a_declared_path_names_no_dataset() {
        let keyed = RelationshipPath::from_steps(vec1![into_dataset("urn:ngsi-ld:Dataset:gfs")]).push(name("measuredBy"));

        assert_eq!(keyed.declared(), RelationshipPath::flat(name("forecast")).push(name("measuredBy")));
        assert_eq!(
            RelationshipPath::flat(name("directedBy")).declared(),
            RelationshipPath::flat(name("directedBy"))
        );
    }
}
