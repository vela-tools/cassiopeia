use crate::{
    dataset_keyed_declaration::{DatasetKeyedDeclaration, DatasetKeyedIndex},
    instance_key::InstanceKey,
    observed_template::ObservedTemplateIndex,
    template::error::TemplateError,
};
use getset::{CopyGetters, Getters};
use jiff::tz::TimeZone;
use serde_json::Value as JsonValue;
use smallvec::SmallVec;
use std::result;

/// What each distinct `observedAt` template of a mapping rendered for one record, in the order of
/// [`ObservationPlan::templates`](crate::observation_plan::ObservationPlan::templates). A mapping
/// declares one template in the common case, which the inline capacity keeps off the heap.
pub type RenderedTimes = SmallVec<[result::Result<JsonValue, TemplateError>; 1]>;

/// What one record of a temporal mapping rendered to be ranked by: each distinct `observedAt`
/// template, the instance each declaration keyed by `datasetId` names, and the zone the record's
/// input writes a time without one in, which the rendered times are read in.
#[derive(Debug, Getters)]
#[getset(get = "pub")]
pub struct RenderedObservations {
    /// What each distinct template rendered.
    times: RenderedTimes,
    /// The instance each declaration keyed by `datasetId` names, in the order of
    /// [`ObservationPlan::keyed`](crate::observation_plan::ObservationPlan::keyed). Empty for a mapping
    /// declaring none, which is the common case and holds nothing on the heap.
    instances: Vec<RenderedInstance>,
    /// The zone the record's input writes a time without one in, when it states one.
    zone: Option<TimeZone>,
}

impl RenderedObservations {
    /// What a record rendered as `times` and naming `instances` ranks by, its times read in `zone`.
    #[must_use]
    pub const fn new(times: RenderedTimes, instances: Vec<RenderedInstance>, zone: Option<TimeZone>) -> RenderedObservations {
        RenderedObservations { times, instances, zone }
    }

    /// The times, the instances, and the zone the times are read in, taken apart.
    #[must_use]
    pub fn into_parts(self) -> (RenderedTimes, Vec<RenderedInstance>, Option<TimeZone>) {
        (self.times, self.instances, self.zone)
    }
}

/// What the instance one record names for a declaration keyed by `datasetId` ranks by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderedTime {
    /// What the distinct template at this index rendered for the whole record, among
    /// [`RenderedObservations::times`].
    Record(ObservedTemplateIndex),
    /// What the declaration's own `observedAt` rendered for one item of its `each`, or `None` when it
    /// failed to render: the item then ranks as carrying no time, and the failure is reported where
    /// the item's instance is resolved, when its record is kept for it.
    Item(Option<JsonValue>),
}

/// The instance one record names for a declaration keyed by `datasetId`, with the attribute it is an
/// instance of and what it ranks by.
#[derive(Debug, Clone, PartialEq, Eq, CopyGetters, Getters)]
pub struct RenderedInstance {
    /// The position of the declaration among those keyed by `datasetId`.
    #[getset(get_copy = "pub")]
    keyed: DatasetKeyedIndex,
    /// The declaration: the attribute it declares and the template its instances rank by.
    declaration: DatasetKeyedDeclaration,
    /// The instance the record names.
    #[getset(get = "pub")]
    key: InstanceKey,
    /// What the instance ranks by.
    #[getset(get = "pub")]
    time: RenderedTime,
}

impl RenderedInstance {
    /// The instance `key` that `declaration`, at `keyed` among the declarations keyed by
    /// `datasetId`, names, ranking by `time`.
    #[must_use]
    pub const fn new(keyed: DatasetKeyedIndex, declaration: DatasetKeyedDeclaration, key: InstanceKey, time: RenderedTime) -> RenderedInstance {
        RenderedInstance { keyed, declaration, key, time }
    }

    /// The position of the top-level attribute the instance belongs to among the entity template's
    /// attributes.
    #[must_use]
    pub fn attribute(&self) -> usize {
        self.declaration.attribute()
    }

    /// The instance the record names and what it ranks by, taken out.
    #[must_use]
    pub fn into_ranking(self) -> (InstanceKey, RenderedTime) {
        (self.key, self.time)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        dataset_keyed_declaration::{DatasetKeyedDeclaration, DatasetKeyedIndex, KeyedTime},
        instance_key::InstanceKey,
        observed_template::ObservedTemplateIndex,
        rendered_observations::{RenderedInstance, RenderedObservations, RenderedTime},
    };
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use smallvec::smallvec;

    #[test]
    fn the_parts_come_back_as_they_were_rendered() {
        let instance = RenderedInstance::new(
            DatasetKeyedIndex::new(0),
            DatasetKeyedDeclaration::new(2, 1, KeyedTime::Record(ObservedTemplateIndex::new(1))),
            InstanceKey::Unwritable,
            RenderedTime::Record(ObservedTemplateIndex::new(1)),
        );
        let observations = RenderedObservations::new(smallvec![Ok(json!("2026-03-01T11:00:00Z"))], vec![instance.clone()], None);

        assert_eq!(observations.times().len(), 1);
        let (times, instances, zone) = observations.into_parts();
        assert_eq!(zone, None);
        assert_eq!(times[0].as_ref().unwrap(), &json!("2026-03-01T11:00:00Z"));
        assert_eq!(instances, [instance]);
        assert_eq!(instances[0].keyed(), DatasetKeyedIndex::new(0));
        assert_eq!(instances[0].attribute(), 2);
        assert_eq!(
            instances[0].clone().into_ranking(),
            (InstanceKey::Unwritable, RenderedTime::Record(ObservedTemplateIndex::new(1)))
        );
    }
}
