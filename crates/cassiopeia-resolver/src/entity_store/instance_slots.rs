use crate::entity_store::{
    observation_instant::ObservationInstant,
    observations::InstanceObservation,
    supersession::{RecordOrdinal, SlotRanking, Supersession},
};
use cassiopeia_ir::{
    observed_records::{InstanceChoice, RecordChoice},
    source_position::SourcePosition,
};
use cassiopeia_mapping::{dataset_keyed_declaration::DatasetKeyedIndex, instance_key::InstanceKey};
use cassiopeia_ngsi_ld::entity::dataset_reference::DatasetReference;
use serde::{Deserialize, Serialize};
use smallvec::{SmallVec, smallvec};

/// The declarations through which one record names one instance, in declaration order. One in the
/// common case, which the inline capacity keeps off the heap.
type NamingDeclarations = SmallVec<[DatasetKeyedIndex; 1]>;

/// The instances a temporal mapping's records named for its declarations keyed by `datasetId`, in a
/// current-state store, each held by the record observed last among those naming it.
///
/// ETSI GS CIM 009 v1.9.1 clause 4.5.5 identifies an attribute instance by the entity, the attribute
/// name and the `datasetId`, so the instance a `datasetId` names is one instance whichever of the
/// attribute's declarations renders it, and clause 4.5.5.3 keeps, of the conflicting versions of one
/// instance, the one with the most recent `observedAt`. Each instance a record names is therefore
/// ranked on its own, by the instant the `observedAt` of the declaration naming it names in that
/// record, and an instance once named stays among the entity's instances. Empty for a mapping
/// declaring no such declaration.
///
/// The slots are kept in the order of their instances, so a record finds the slot of each instance
/// it names by a binary search rather than by a scan of every instance the entity's records named.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct InstanceSlots(Vec<InstanceSlot>);

/// What one slot ranks records in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum SlotSubject {
    /// The instance the `datasetId` `dataset` names of the top-level attribute at `attribute`,
    /// whichever of the attribute's declarations names it.
    Instance {
        /// The position of the attribute among the entity template's attributes.
        attribute: usize,
        /// The instance's `datasetId`, or the default instance.
        dataset: DatasetReference,
    },
    /// The records whose `datasetId` for the declaration names no instance it can write, which are
    /// ranked together, apart from those of every other declaration: such a record names no instance
    /// another declaration could name.
    Unwritable(DatasetKeyedIndex),
}

impl SlotSubject {
    /// The instance the subject is, by the `datasetId` its records name for it.
    fn into_key(self) -> InstanceKey {
        match self {
            SlotSubject::Instance { dataset, .. } => InstanceKey::Instance(dataset),
            SlotSubject::Unwritable(_) => InstanceKey::Unwritable,
        }
    }

    /// What the declaration `keyed`, of the top-level attribute at `attribute`, naming `key` ranks a
    /// record in.
    fn of(keyed: DatasetKeyedIndex, attribute: usize, key: InstanceKey) -> SlotSubject {
        match key {
            InstanceKey::Instance(dataset) => SlotSubject::Instance { attribute, dataset },
            InstanceKey::Unwritable => SlotSubject::Unwritable(keyed),
        }
    }
}

/// One instance a record names, and how the record ranks in it.
struct NamedInstance {
    /// The instance.
    subject: SlotSubject,
    /// Where the record names the instance among the instances it names, which orders the instances
    /// first named by one record as the record names them, the items of an `each` in their order.
    order: usize,
    /// The declarations of the record naming the instance: the first gives it, and each later one
    /// names it again in the same record, which the extractor drops and reports.
    named_by: NamingDeclarations,
    /// The instant the first declaration's `observedAt` names in the record, which the record ranks
    /// by in the instance, since that declaration's instance is the one kept.
    instant: Option<ObservationInstant>,
}

/// The instances one record names in `observations`, each once, in the order it first names them.
///
/// The items of a declaration's `each` may name one instance twice; it is named through that
/// declaration once, and the first item naming it ranks it.
fn named_instances(observations: Vec<InstanceObservation>) -> Vec<NamedInstance> {
    let mut named: Vec<NamedInstance> = Vec::with_capacity(observations.len());
    for observation in observations {
        let (keyed, attribute, key, instant) = observation.into_parts();
        let subject = SlotSubject::of(keyed, attribute, key);
        match named.iter_mut().find(|instance| instance.subject == subject) {
            Some(instance) if instance.named_by.contains(&keyed) => {}
            Some(instance) => instance.named_by.push(keyed),
            None => named.push(NamedInstance {
                subject,
                order: named.len(),
                named_by: smallvec![keyed],
                instant,
            }),
        }
    }
    named
}

/// One instance, and the record holding it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct InstanceSlot {
    /// The instance.
    subject: SlotSubject,
    /// The declarations through which the record holding the instance names it.
    named_by: NamingDeclarations,
    /// The earliest place in the source a record named the instance at, and where that record names
    /// it among the instances it names, which order the instances whichever order their records
    /// reach the store in.
    first_named_at: (SourcePosition, usize),
    /// The record holding the instance.
    ranking: SlotRanking,
}

impl InstanceSlot {
    /// The slot of an instance first named by the record `record`, standing at `position`.
    fn opened(named: NamedInstance, position: SourcePosition, record: RecordOrdinal) -> InstanceSlot {
        InstanceSlot {
            subject: named.subject,
            named_by: named.named_by,
            first_named_at: (position, named.order),
            ranking: SlotRanking::first(named.instant, position, record),
        }
    }
}

impl InstanceSlots {
    /// The instances the mapping's first record for an id, `record`, standing at `position`, names in
    /// `observations`, each held by it.
    pub(crate) fn opened(observations: Vec<InstanceObservation>, position: SourcePosition, record: RecordOrdinal) -> InstanceSlots {
        let mut slots: Vec<InstanceSlot> = named_instances(observations)
            .into_iter()
            .map(|named| InstanceSlot::opened(named, position, record))
            .collect();
        // A record names each instance once, so no two slots share a subject.
        slots.sort_unstable_by(|a, b| a.subject.cmp(&b.subject));
        InstanceSlots(slots)
    }

    /// Ranks the instances a further record, `record`, standing at `position`, names in
    /// `observations` against the records holding them, opening each it names first, and says whether
    /// the record holds one of them now.
    pub(crate) fn rank(&mut self, observations: Vec<InstanceObservation>, position: SourcePosition, record: RecordOrdinal) -> Supersession {
        let mut supersession = Supersession::Stale;
        for named in named_instances(observations) {
            let taken = match self.0.binary_search_by(|slot| slot.subject.cmp(&named.subject)) {
                Ok(found) => {
                    let slot = &mut self.0[found];
                    slot.first_named_at = slot.first_named_at.min((position, named.order));
                    let taken = slot.ranking.rank(named.instant, position, record);
                    if taken == Supersession::Supersedes {
                        slot.named_by = named.named_by;
                    }
                    taken
                }
                Err(place) => {
                    self.0.insert(place, InstanceSlot::opened(named, position, record));
                    Supersession::Supersedes
                }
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

    /// Every instance, with the record `choice_of` names for the record holding it, once for each
    /// declaration through which that record names it, in the order the source first named the
    /// instances; two instances first named by one record are ordered as it names them.
    pub(crate) fn into_choices(self, choice_of: impl Fn(RecordOrdinal) -> RecordChoice) -> Vec<InstanceChoice> {
        let mut slots = self.0;
        slots.sort_unstable_by(|a, b| (a.first_named_at, &a.subject).cmp(&(b.first_named_at, &b.subject)));
        slots
            .into_iter()
            .flat_map(|slot| {
                let choice = choice_of(slot.ranking.record());
                let key = slot.subject.into_key();
                // Each choice owns the key of the instance it keeps, which every declaration naming it
                // shares.
                slot.named_by.into_iter().map(move |keyed| InstanceChoice::new(keyed, key.clone(), choice))
            })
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
        dataset_keyed_declaration::{DatasetKeyedDeclaration, DatasetKeyedIndex, KeyedTime},
        instance_key::InstanceKey,
        observed_template::ObservedTemplateIndex,
        rendered_observations::{RenderedInstance, RenderedTime},
    };
    use cassiopeia_ngsi_ld::{
        entity::{dataset_id::DatasetId, dataset_reference::DatasetReference},
        value::time_reading::TimeReading,
    };
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::num::NonZeroU64;

    const FORECAST: DatasetKeyedIndex = DatasetKeyedIndex::new(0);
    const SECOND: DatasetKeyedIndex = DatasetKeyedIndex::new(1);

    fn dataset(name: &str) -> InstanceKey {
        InstanceKey::Instance(DatasetReference::Named(DatasetId::new(&format!("urn:ngsi-ld:Dataset:{name}")).unwrap()))
    }

    /// What a record ranks by whose `observedAt` templates render `times` and which names, for each
    /// declaration of one attribute listed in `named`, in declaration order, the instance it names
    /// and the template it ranks by.
    fn naming(times: &[&str], named: &[(DatasetKeyedIndex, &InstanceKey, usize)]) -> Vec<InstanceObservation> {
        let instances = named
            .iter()
            .map(|(keyed, key, template)| {
                RenderedInstance::new(
                    *keyed,
                    DatasetKeyedDeclaration::new(0, keyed.get(), KeyedTime::Record(ObservedTemplateIndex::new(*template))),
                    (*key).clone(),
                    RenderedTime::Record(ObservedTemplateIndex::new(*template)),
                )
            })
            .collect();
        let (_, _, instances, _) = Observations::of(
            times.iter().map(|time| RecordTimestamp::read(json!(time), TimeReading::default())),
            &[],
            instances,
            TimeReading::default(),
        )
        .into_parts();
        instances
    }

    /// What a record observed at `time` and naming `key` for the one keyed declaration ranks by.
    fn named(key: &InstanceKey, time: &str) -> Vec<InstanceObservation> {
        naming(&[time], &[(FORECAST, key, 0)])
    }

    fn ordinal(count: u64) -> RecordOrdinal {
        RecordOrdinal::new(NonZeroU64::new(count).unwrap())
    }

    fn at(record: usize) -> SourcePosition {
        SourcePosition::first_of(0).advanced(record)
    }

    /// The instances the records give, each what it ranks by at its place in the source, when they
    /// arrive in `order`, each named by the place of the record holding it.
    fn folded_records(records: &[Vec<InstanceObservation>], order: &[usize]) -> Vec<InstanceChoice> {
        let arrival = |count: usize| (records[order[count]].clone(), at(order[count]), ordinal(u64::try_from(count).unwrap() + 1));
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

    /// The instances `records`, each the key it names for the one keyed declaration and its time,
    /// give when they arrive in `order`.
    fn folded(records: &[(InstanceKey, &str)], order: &[usize]) -> Vec<InstanceChoice> {
        let records: Vec<Vec<InstanceObservation>> = records.iter().map(|(key, time)| named(key, time)).collect();
        folded_records(&records, order)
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
                    InstanceChoice::new(FORECAST, dataset("ecmwf"), RecordChoice::Observed(2)),
                    InstanceChoice::new(FORECAST, dataset("gfs"), RecordChoice::Observed(1)),
                ],
                "{order:?}"
            );
        }
    }

    #[test]
    fn a_dataset_two_declarations_of_one_attribute_name_is_one_instance_held_by_the_record_observed_last_in_it() {
        let (a, b, c) = (dataset("a"), dataset("b"), dataset("c"));
        let records = [
            naming(&["2026-03-01T10:00:00Z"], &[(FORECAST, &a, 0), (SECOND, &a, 0)]),
            naming(&["2026-03-01T11:00:00Z"], &[(FORECAST, &b, 0), (SECOND, &a, 0)]),
            naming(&["2026-03-01T09:00:00Z"], &[(FORECAST, &c, 0), (SECOND, &b, 0)]),
        ];
        for order in EVERY_ORDER_OF_THREE {
            assert_eq!(
                folded_records(&records, &order),
                [
                    InstanceChoice::new(SECOND, dataset("a"), RecordChoice::Observed(1)),
                    InstanceChoice::new(FORECAST, dataset("b"), RecordChoice::Observed(1)),
                    InstanceChoice::new(FORECAST, dataset("c"), RecordChoice::Observed(2)),
                ],
                "{order:?}"
            );
        }
    }

    #[test]
    fn a_record_naming_one_dataset_through_two_declarations_ranks_by_the_first_and_names_it_through_both() {
        let a = dataset("a");
        let twice = naming(&["2026-03-01T10:00:00Z", "2026-03-01T12:00:00Z"], &[(FORECAST, &a, 0), (SECOND, &a, 1)]);
        let once = naming(&["2026-03-01T11:00:00Z", "2026-03-01T11:00:00Z"], &[(FORECAST, &a, 0)]);

        assert_eq!(
            // The record named once is folded again below, so this fold takes a copy of it.
            folded_records(&[once.clone(), twice], &[0, 1]),
            [InstanceChoice::new(FORECAST, dataset("a"), RecordChoice::Observed(0))]
        );
        let later = naming(&["2026-03-01T13:00:00Z", "2026-03-01T13:00:00Z"], &[(FORECAST, &a, 0), (SECOND, &a, 1)]);
        assert_eq!(
            folded_records(&[once, later], &[1, 0]),
            [
                InstanceChoice::new(FORECAST, dataset("a"), RecordChoice::Observed(1)),
                InstanceChoice::new(SECOND, dataset("a"), RecordChoice::Observed(1)),
            ]
        );
    }

    #[test]
    fn records_naming_no_writable_instance_are_ranked_per_declaration() {
        let records = [
            naming(&["2026-03-01T10:00:00Z"], &[(FORECAST, &InstanceKey::Unwritable, 0)]),
            naming(&["2026-03-01T09:00:00Z"], &[(SECOND, &InstanceKey::Unwritable, 0)]),
        ];

        assert_eq!(
            folded_records(&records, &[0, 1]),
            [
                InstanceChoice::new(FORECAST, InstanceKey::Unwritable, RecordChoice::Observed(0)),
                InstanceChoice::new(SECOND, InstanceKey::Unwritable, RecordChoice::Observed(1)),
            ]
        );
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
                [0, 1, 2].map(|index| InstanceChoice::new(FORECAST, records[index].0.clone(), RecordChoice::Observed(index))),
                "{order:?}"
            );
        }
    }

    #[test]
    fn each_record_finds_the_instance_it_names_among_instances_first_named_in_any_order() {
        let records = [
            (dataset("d"), "2026-03-01T10:00:00Z"),
            (dataset("b"), "2026-03-01T10:00:00Z"),
            (dataset("a"), "2026-03-01T10:00:00Z"),
            (dataset("c"), "2026-03-01T10:00:00Z"),
            (dataset("a"), "2026-03-01T11:00:00Z"),
            (dataset("d"), "2026-03-01T11:00:00Z"),
            (dataset("c"), "2026-03-01T09:00:00Z"),
            (dataset("b"), "2026-03-01T12:00:00Z"),
        ];

        assert_eq!(
            folded(&records, &[0, 1, 2, 3, 4, 5, 6, 7]),
            [5, 7, 4, 3].map(|index| InstanceChoice::new(FORECAST, records[index].0.clone(), RecordChoice::Observed(index)))
        );
    }

    #[test]
    fn the_items_of_an_each_name_each_dataset_once_in_their_order_and_each_ranks_on_its_own() {
        let (ebike, bike) = (dataset("ebike"), dataset("bike"));
        let records = [
            naming(&["2026-11-26T10:00:00Z"], &[(FORECAST, &ebike, 0), (FORECAST, &bike, 0), (FORECAST, &ebike, 0)]),
            naming(&["2026-11-26T10:05:00Z"], &[(FORECAST, &bike, 0)]),
        ];
        for order in [[0, 1], [1, 0]] {
            assert_eq!(
                folded_records(&records, &order),
                [
                    InstanceChoice::new(FORECAST, ebike.clone(), RecordChoice::Observed(0)),
                    InstanceChoice::new(FORECAST, bike.clone(), RecordChoice::Observed(1)),
                ],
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
        let mut slots = InstanceSlots::opened(
            naming(
                &["2026-03-01T10:00:00Z"],
                &[(FORECAST, &dataset("a"), 0), (SECOND, &InstanceKey::Unwritable, 0)],
            ),
            at(0),
            ordinal(1),
        );
        let mut read_back: InstanceSlots = rmp_serde::from_slice(&rmp_serde::to_vec(&slots).unwrap()).unwrap();
        assert_eq!(read_back, slots);

        for held in [&mut slots, &mut read_back] {
            held.rank(naming(&["2026-03-01T11:00:00Z"], &[(SECOND, &dataset("a"), 0)]), at(1), ordinal(2));
        }
        assert_eq!(read_back, slots);
    }
}
