use crate::{
    dataset_keyed_declaration::DatasetKeyedIndex,
    instance_key::InstanceKey,
    observed_template::ObservedTemplateIndex,
    template::error::TemplateError,
};
use getset::{CopyGetters, Getters};
use serde_json::Value as JsonValue;
use smallvec::SmallVec;
use std::result;

/// What each distinct `observedAt` template of a mapping rendered for one record, in the order of
/// [`ObservationPlan::templates`](crate::observation_plan::ObservationPlan::templates). A mapping
/// declares one template in the common case, which the inline capacity keeps off the heap.
pub type RenderedTimes = SmallVec<[result::Result<JsonValue, TemplateError>; 1]>;

/// What one record of a temporal mapping rendered to be ranked by: each distinct `observedAt`
/// template, and the instance each declaration keyed by `datasetId` names.
#[derive(Debug, Getters)]
#[getset(get = "pub")]
pub struct RenderedObservations {
    /// What each distinct template rendered.
    times: RenderedTimes,
    /// The instance each declaration keyed by `datasetId` names, in the order of
    /// [`ObservationPlan::keyed`](crate::observation_plan::ObservationPlan::keyed). Empty for a mapping
    /// declaring none, which is the common case and holds nothing on the heap.
    instances: Vec<RenderedInstance>,
}

impl RenderedObservations {
    /// What a record rendered as `times` and naming `instances` ranks by.
    #[must_use]
    pub const fn new(times: RenderedTimes, instances: Vec<RenderedInstance>) -> RenderedObservations {
        RenderedObservations { times, instances }
    }

    /// The times and the instances, taken apart.
    #[must_use]
    pub fn into_parts(self) -> (RenderedTimes, Vec<RenderedInstance>) {
        (self.times, self.instances)
    }
}

/// The instance one record names for a declaration keyed by `datasetId`, with the template that
/// instance ranks by.
#[derive(Debug, Clone, PartialEq, Eq, CopyGetters, Getters)]
pub struct RenderedInstance {
    /// The declaration.
    #[getset(get_copy = "pub")]
    keyed: DatasetKeyedIndex,
    /// The `observedAt` template the instance ranks by.
    #[getset(get_copy = "pub")]
    observed_at: ObservedTemplateIndex,
    /// The instance the record names.
    #[getset(get = "pub")]
    key: InstanceKey,
}

impl RenderedInstance {
    /// The instance `key` the declaration `keyed` names, ranking by the template `observed_at`.
    #[must_use]
    pub const fn new(keyed: DatasetKeyedIndex, observed_at: ObservedTemplateIndex, key: InstanceKey) -> RenderedInstance {
        RenderedInstance { keyed, observed_at, key }
    }

    /// The instance the record names, taken out.
    #[must_use]
    pub fn into_key(self) -> InstanceKey {
        self.key
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        dataset_keyed_declaration::DatasetKeyedIndex,
        instance_key::InstanceKey,
        observed_template::ObservedTemplateIndex,
        rendered_observations::{RenderedInstance, RenderedObservations},
    };
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use smallvec::smallvec;

    #[test]
    fn the_parts_come_back_as_they_were_rendered() {
        let instance = RenderedInstance::new(DatasetKeyedIndex::new(0), ObservedTemplateIndex::new(1), InstanceKey::Unwritable);
        let observations = RenderedObservations::new(smallvec![Ok(json!("2026-03-01T11:00:00Z"))], vec![instance.clone()]);

        assert_eq!(observations.times().len(), 1);
        let (times, instances) = observations.into_parts();
        assert_eq!(times[0].as_ref().unwrap(), &json!("2026-03-01T11:00:00Z"));
        assert_eq!(instances, [instance]);
        assert_eq!(instances[0].keyed(), DatasetKeyedIndex::new(0));
        assert_eq!(instances[0].observed_at(), ObservedTemplateIndex::new(1));
        assert_eq!(instances[0].clone().into_key(), InstanceKey::Unwritable);
    }
}
