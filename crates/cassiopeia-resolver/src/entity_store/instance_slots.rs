use crate::entity_store::{
    observations::InstanceObservation,
    supersession::{RecordOrdinal, SlotRanking, Supersession},
};
use cassiopeia_ir::{
    observed_records::{InstanceChoice, RecordChoice},
    source_position::SourcePosition,
};
use cassiopeia_mapping::{dataset_keyed_declaration::DatasetKeyedIndex, instance_key::InstanceKey};
use serde::{Deserialize, Serialize};

/// The instances a temporal mapping's records named for its declarations keyed by `datasetId`, in a
/// current-state store, each held by the record observed last among those naming it.
///
/// ETSI GS CIM 009 v1.9.1 clause 4.5.5 identifies an attribute instance by the entity, the attribute
/// name and the `datasetId`, and clause 4.5.5.3 keeps, of the conflicting versions of one instance,
/// the one with the most recent `observedAt`. Each instance a record names is therefore ranked on its
/// own, by the instant its declaration's `observedAt` names in that record, and an instance once
/// named stays among the entity's instances. Empty for a mapping declaring no such declaration.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct InstanceSlots(Vec<InstanceSlot>);

/// One instance of a declaration keyed by `datasetId`, and the record holding it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct InstanceSlot {
    /// The declaration giving the instance.
    keyed: DatasetKeyedIndex,
    /// The instance.
    key: InstanceKey,
    /// The earliest place in the source a record named the instance at, which orders the
    /// declaration's instances whichever order its records reach the store in.
    first_named_at: SourcePosition,
    /// The record holding the instance.
    ranking: SlotRanking,
}

impl InstanceSlots {
    /// The instances the mapping's first record for an id, `record`, standing at `position`, names in
    /// `observations`, each held by it.
    pub(crate) fn opened(observations: Vec<InstanceObservation>, position: SourcePosition, record: RecordOrdinal) -> InstanceSlots {
        InstanceSlots(
            observations
                .into_iter()
                .map(|observation| {
                    let (keyed, key, instant) = observation.into_parts();
                    InstanceSlot {
                        keyed,
                        key,
                        first_named_at: position,
                        ranking: SlotRanking::first(instant, position, record),
                    }
                })
                .collect(),
        )
    }

    /// Ranks the instances a further record, `record`, standing at `position`, names in
    /// `observations` against the records holding them, opening each it names first, and says whether
    /// the record holds one of them now.
    pub(crate) fn rank(&mut self, observations: Vec<InstanceObservation>, position: SourcePosition, record: RecordOrdinal) -> Supersession {
        let mut supersession = Supersession::Stale;
        for observation in observations {
            let (keyed, key, instant) = observation.into_parts();
            let taken = if let Some(slot) = self.0.iter_mut().find(|slot| slot.keyed == keyed && slot.key == key) {
                slot.first_named_at = slot.first_named_at.min(position);
                slot.ranking.rank(instant, position, record)
            } else {
                self.0.push(InstanceSlot {
                    keyed,
                    key,
                    first_named_at: position,
                    ranking: SlotRanking::first(instant, position, record),
                });
                Supersession::Supersedes
            };
            if taken == Supersession::Supersedes {
                supersession = Supersession::Supersedes;
            }
        }
        supersession
    }

    /// Whether some instance is held by the record `record`.
    pub(crate) fn holds(&self, record: RecordOrdinal) -> bool {
        self.0.iter().any(|slot| slot.ranking.record() == record)
    }

    /// Every instance, with the record `choice_of` names for the record holding it, declaration by
    /// declaration, each declaration's in the order the source first named them; two instances first
    /// named at one place, by one record the source expanded into the entity twice, are ordered by
    /// their `datasetId`s.
    pub(crate) fn into_choices(self, choice_of: impl Fn(RecordOrdinal) -> RecordChoice) -> Vec<InstanceChoice> {
        let mut slots = self.0;
        slots.sort_unstable_by(|a, b| (a.keyed, a.first_named_at, &a.key).cmp(&(b.keyed, b.first_named_at, &b.key)));
        slots
            .into_iter()
            .map(|slot| InstanceChoice::new(slot.keyed, choice_of(slot.ranking.record())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        entity_store::{
            instance_slots::InstanceSlots,
            observations::{InstanceObservation, Observations},
            record_timestamp::RecordTimestamp,
            supersession::{RecordOrdinal, Supersession},
        },
        test_order::EVERY_ORDER_OF_THREE,
    };
    use cassiopeia_ir::{
        observed_records::{InstanceChoice, RecordChoice},
        source_position::SourcePosition,
    };
    use cassiopeia_mapping::{
        dataset_keyed_declaration::DatasetKeyedIndex,
        instance_key::InstanceKey,
        observed_template::ObservedTemplateIndex,
        rendered_observations::RenderedInstance,
    };
    use cassiopeia_ngsi_ld::entity::{dataset_id::DatasetId, dataset_reference::DatasetReference};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::num::NonZeroU64;

    const FORECAST: DatasetKeyedIndex = DatasetKeyedIndex::new(0);

    fn dataset(name: &str) -> InstanceKey {
        InstanceKey::Instance(DatasetReference::Named(DatasetId::new(&format!("urn:ngsi-ld:Dataset:{name}")).unwrap()))
    }

    /// What a record observed at `time` and naming `key` for the one keyed declaration ranks by.
    fn named(key: &InstanceKey, time: &str) -> Vec<InstanceObservation> {
        let instance = RenderedInstance::new(FORECAST, ObservedTemplateIndex::new(0), key.clone());
        let (_, _, instances, _) = Observations::of([RecordTimestamp::read(json!(time))], &[], vec![instance]).into_parts();
        instances
    }

    fn ordinal(count: u64) -> RecordOrdinal {
        RecordOrdinal::new(NonZeroU64::new(count).unwrap())
    }

    fn at(record: usize) -> SourcePosition {
        SourcePosition::first_of(0).advanced(record)
    }

    /// The instances `records`, each the key it names, its time and its place in the source, give
    /// when they arrive in `order`, each named by the place of the record holding it.
    fn folded(records: &[(InstanceKey, &str)], order: &[usize]) -> Vec<InstanceChoice> {
        let arrival = |count: usize| {
            let (key, time) = &records[order[count]];
            (named(key, time), at(order[count]), ordinal(u64::try_from(count).unwrap() + 1))
        };
        let (observations, position, record) = arrival(0);
        let mut slots = InstanceSlots::opened(observations, position, record);
        for count in 1..order.len() {
            let (observations, position, record) = arrival(count);
            slots.rank(observations, position, record);
        }
        slots.into_choices(|record| {
            let count = (0..order.len()).find(|count| ordinal(u64::try_from(*count).unwrap() + 1) == record).unwrap();
            RecordChoice::Observed(order[count])
        })
    }

    #[test]
    fn each_dataset_is_one_instance_held_by_the_record_observed_last_among_those_naming_it_whatever_the_order() {
        let records = [
            (dataset("ecmwf"), "2026-03-01T10:00:00Z"),
            (dataset("gfs"), "2026-03-01T12:00:00Z"),
            (dataset("ecmwf"), "2026-03-01T11:00:00Z"),
        ];
        for order in EVERY_ORDER_OF_THREE {
            assert_eq!(
                folded(&records, &order),
                [
                    InstanceChoice::new(FORECAST, RecordChoice::Observed(2)),
                    InstanceChoice::new(FORECAST, RecordChoice::Observed(1)),
                ],
                "{order:?}"
            );
        }
    }

    #[test]
    fn instances_are_ordered_by_where_the_source_first_names_them_whatever_the_order() {
        let records = [
            (dataset("gfs"), "2026-03-01T09:00:00Z"),
            (dataset("ecmwf"), "2026-03-01T10:00:00Z"),
            (InstanceKey::Instance(DatasetReference::Default), "2026-03-01T08:00:00Z"),
        ];
        for order in EVERY_ORDER_OF_THREE {
            assert_eq!(
                folded(&records, &order),
                [0, 1, 2].map(|index| InstanceChoice::new(FORECAST, RecordChoice::Observed(index))),
                "{order:?}"
            );
        }
    }

    #[test]
    fn a_record_holds_an_instance_it_names_first_or_names_last() {
        let mut slots = InstanceSlots::opened(named(&dataset("a"), "2026-03-01T10:00:00Z"), at(0), ordinal(1));

        assert_eq!(
            slots.rank(named(&dataset("b"), "2026-03-01T09:00:00Z"), at(1), ordinal(2)),
            Supersession::Supersedes
        );
        assert_eq!(slots.rank(named(&dataset("a"), "2026-03-01T09:30:00Z"), at(2), ordinal(3)), Supersession::Stale);
        assert_eq!(
            slots.rank(named(&dataset("a"), "2026-03-01T11:00:00Z"), at(3), ordinal(4)),
            Supersession::Supersedes
        );
        assert!(!slots.holds(ordinal(1)));
        assert!(slots.holds(ordinal(2)));
        assert!(!slots.holds(ordinal(3)));
        assert!(slots.holds(ordinal(4)));
    }

    #[test]
    fn instances_read_back_from_their_wire_form_rank_further_records_by_the_same_rules() {
        let mut slots = InstanceSlots::opened(named(&dataset("a"), "2026-03-01T10:00:00Z"), at(0), ordinal(1));
        let mut read_back: InstanceSlots = rmp_serde::from_slice(&rmp_serde::to_vec(&slots).unwrap()).unwrap();
        assert_eq!(read_back, slots);

        for held in [&mut slots, &mut read_back] {
            held.rank(named(&dataset("a"), "2026-03-01T11:00:00Z"), at(1), ordinal(2));
        }
        assert_eq!(read_back, slots);
    }
}
