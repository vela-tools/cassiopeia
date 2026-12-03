use crate::entity_store::{observation_instant::ObservationInstant, record_failures::RecordFailures, record_timestamp::RecordTimestamp};
use cassiopeia_mapping::{
    dataset_keyed_declaration::DatasetKeyedIndex,
    instance_key::InstanceKey,
    observed_template::ObservedTemplateIndex,
    rendered_observations::{RenderedInstance, RenderedTime},
};
use cassiopeia_ngsi_ld::value::time_reading::TimeReading;
use smallvec::SmallVec;

/// How a record of a temporal mapping ranks in a current-state store: by the latest instant over
/// every `observedAt` template its mapping declares, in each slot by the instant its slot's template
/// names, and in each instance it names for a declaration keyed by `datasetId` by the instant that
/// declaration's template names.
///
/// A record takes part in every slot and every instance it names whatever values it holds, so a
/// newer record without a value still wins the slot, or the instance, and the attribute, or the
/// instance, is absent, as it would be from a record kept whole.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Observations {
    /// The latest instant any of the record's templates names, which ranks it as the record observed
    /// last.
    latest: Option<ObservationInstant>,
    /// The instant each slot's template names, slot by slot. Empty for a mapping without slots, so
    /// the common single-template record holds nothing on the heap.
    slots: Vec<Option<ObservationInstant>>,
    /// The instance the record names for each declaration keyed by `datasetId`, with the instant it
    /// ranks by. Empty for a mapping declaring none.
    instances: Vec<InstanceObservation>,
    /// The losses the record's templates met.
    failures: RecordFailures,
}

/// How a record ranks in the instance it names for one declaration keyed by `datasetId`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceObservation {
    /// The declaration.
    keyed: DatasetKeyedIndex,
    /// The position of the top-level attribute the declaration declares among the entity template's
    /// attributes.
    attribute: usize,
    /// The instance the record names.
    key: InstanceKey,
    /// The instant the declaration's `observedAt` names in the record, or in the item of its
    /// `each` that names the instance.
    instant: Option<ObservationInstant>,
}

impl InstanceObservation {
    /// The declaration, the position of its attribute, the instance and the instant, taken apart.
    #[must_use]
    pub fn into_parts(self) -> (DatasetKeyedIndex, usize, InstanceKey, Option<ObservationInstant>) {
        (self.keyed, self.attribute, self.key, self.instant)
    }
}

impl Observations {
    /// What a record whose templates yielded `timestamps`, one per template in the order of the
    /// mapping's [`ObservationPlan`](cassiopeia_mapping::observation_plan::ObservationPlan), and which
    /// names `instances` for the declarations keyed by `datasetId`, ranks by, in slots ranking by
    /// `slot_templates`, an item's own time read as `reading` says.
    ///
    /// The record is observed last at the latest instant any of them names, an item's own time
    /// included.
    #[must_use]
    pub fn of(
        timestamps: impl IntoIterator<Item = RecordTimestamp>,
        slot_templates: &[ObservedTemplateIndex],
        instances: Vec<RenderedInstance>,
        reading: TimeReading<'_>,
    ) -> Observations {
        let mut failures = RecordFailures::default();
        let instants: SmallVec<[Option<ObservationInstant>; 2]> = timestamps
            .into_iter()
            .enumerate()
            .map(|(index, timestamp)| {
                let instant = timestamp.instant();
                failures.note(ObservedTemplateIndex::new(index), timestamp);
                instant
            })
            .collect();
        let instant_of = |template: ObservedTemplateIndex| instants.get(template.get()).copied().flatten();
        let instances: Vec<InstanceObservation> = instances
            .into_iter()
            .map(|instance| {
                let (keyed, attribute) = (instance.keyed(), instance.attribute());
                let (key, time) = instance.into_ranking();
                let instant = match time {
                    RenderedTime::Record(template) => instant_of(template),
                    RenderedTime::Item(rendered) => rendered.and_then(|rendered| RecordTimestamp::read(rendered, reading).instant()),
                };
                InstanceObservation {
                    keyed,
                    attribute,
                    key,
                    instant,
                }
            })
            .collect();
        Observations {
            latest: instants
                .iter()
                .copied()
                .chain(instances.iter().map(|instance| instance.instant))
                .max()
                .flatten(),
            slots: slot_templates.iter().copied().map(instant_of).collect(),
            instances,
            failures,
        }
    }

    /// The parts a store ranks the record by: its latest instant, each slot's instant, each instance
    /// it names with its instant, and its losses.
    #[must_use]
    pub fn into_parts(
        self,
    ) -> (
        Option<ObservationInstant>,
        Vec<Option<ObservationInstant>>,
        Vec<InstanceObservation>,
        RecordFailures,
    ) {
        (self.latest, self.slots, self.instances, self.failures)
    }
}

/// How a record a store is handed ranks against the other records of its mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordRanking {
    /// The record carries nothing to rank by: its mapping declares no `observedAt`, so a
    /// current-state store merges it with the mapping's other records, or the store keeps every
    /// record as a series does.
    Unranked,
    /// The record ranks by these observations.
    Ranked(Observations),
}

impl RecordRanking {
    /// The observations the record ranks by; none for a record that carries nothing to rank by,
    /// which ranks below every observed one.
    #[must_use]
    pub fn into_observations(self) -> Observations {
        match self {
            RecordRanking::Ranked(observations) => observations,
            RecordRanking::Unranked => Observations::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::entity_store::{
        observation_instant::ObservationInstant,
        observations::{InstanceObservation, Observations, RecordRanking},
        record_failures::RecordFailures,
        record_timestamp::RecordTimestamp,
    };
    use cassiopeia_mapping::{
        dataset_keyed_declaration::{DatasetKeyedDeclaration, DatasetKeyedIndex, KeyedTime},
        instance_key::InstanceKey,
        observed_at::ObservedAt,
        observed_template::ObservedTemplateIndex,
        rendered_observations::{RenderedInstance, RenderedTime},
    };
    use cassiopeia_ngsi_ld::{entity::dataset_reference::DatasetReference, value::time_reading::TimeReading};
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn instant(text: &str) -> ObservationInstant {
        ObservationInstant::from(text.parse::<DateTime<Utc>>().unwrap())
    }

    fn timestamp(text: &str) -> RecordTimestamp {
        RecordTimestamp::read(json!(text), TimeReading::default())
    }

    #[test]
    fn one_template_ranks_the_record_by_its_instant_in_no_slot() {
        let observations = Observations::of([timestamp("2026-03-01T11:00:00Z")], &[], Vec::new(), TimeReading::default());

        assert_eq!(
            observations.into_parts(),
            (Some(instant("2026-03-01T11:00:00Z")), Vec::new(), Vec::new(), RecordFailures::default())
        );
    }

    #[test]
    fn the_latest_template_ranks_the_record_and_each_slot_ranks_by_its_own() {
        let observations = Observations::of(
            [timestamp("2026-03-01T09:00:00Z"), timestamp("soon"), timestamp("2026-03-01T12:00:00Z")],
            &[ObservedTemplateIndex::new(2), ObservedTemplateIndex::new(1), ObservedTemplateIndex::new(0)],
            Vec::new(),
            TimeReading::default(),
        );

        let (latest, slots, _, failures) = observations.into_parts();
        assert_eq!(latest, Some(instant("2026-03-01T12:00:00Z")));
        assert_eq!(slots, [Some(instant("2026-03-01T12:00:00Z")), None, Some(instant("2026-03-01T09:00:00Z"))]);
        assert_eq!(
            failures.into_unreadable().collect::<Vec<_>>(),
            [(ObservedTemplateIndex::new(1), ObservedAt::new("soon"))]
        );
    }

    #[test]
    fn a_record_without_any_instant_ranks_by_none() {
        let observations = Observations::of(
            [RecordTimestamp::Absent, RecordTimestamp::Unresolvable],
            &[ObservedTemplateIndex::new(0)],
            Vec::new(),
            TimeReading::default(),
        );

        let (latest, slots, _, failures) = observations.into_parts();
        assert_eq!((latest, slots), (None, vec![None]));
        assert!(failures.any_unresolvable());
    }

    #[test]
    fn each_instance_a_record_names_ranks_by_the_template_of_its_declaration() {
        let default = InstanceKey::Instance(DatasetReference::Default);
        let observations = Observations::of(
            [timestamp("2026-03-01T09:00:00Z"), timestamp("2026-03-01T12:00:00Z")],
            &[],
            vec![
                RenderedInstance::new(
                    DatasetKeyedIndex::new(0),
                    DatasetKeyedDeclaration::new(0, 0, KeyedTime::Record(ObservedTemplateIndex::new(1))),
                    default.clone(),
                    RenderedTime::Record(ObservedTemplateIndex::new(1)),
                ),
                RenderedInstance::new(
                    DatasetKeyedIndex::new(1),
                    DatasetKeyedDeclaration::new(2, 0, KeyedTime::Record(ObservedTemplateIndex::new(0))),
                    InstanceKey::Unwritable,
                    RenderedTime::Record(ObservedTemplateIndex::new(0)),
                ),
            ],
            TimeReading::default(),
        );

        let (latest, _, instances, _) = observations.into_parts();
        assert_eq!(latest, Some(instant("2026-03-01T12:00:00Z")));
        assert_eq!(
            instances.into_iter().map(InstanceObservation::into_parts).collect::<Vec<_>>(),
            [
                (DatasetKeyedIndex::new(0), 0, default, Some(instant("2026-03-01T12:00:00Z"))),
                (DatasetKeyedIndex::new(1), 2, InstanceKey::Unwritable, Some(instant("2026-03-01T09:00:00Z"))),
            ]
        );
    }

    #[test]
    fn an_unranked_record_ranks_as_observed_at_no_instant() {
        assert_eq!(RecordRanking::Unranked.into_observations(), Observations::default());
        let ranked = Observations::of([timestamp("2026-03-01T11:00:00Z")], &[], Vec::new(), TimeReading::default());
        assert_eq!(RecordRanking::Ranked(ranked.clone()).into_observations(), ranked);
    }
}
