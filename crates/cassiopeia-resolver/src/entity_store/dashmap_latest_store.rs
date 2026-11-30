use crate::{
    entity_store::{
        concurrent_scopes::ConcurrentScopes,
        entity_order::in_source_order,
        error::{EntityStoreError, Result},
        latest_slot::{IncomingRecord, LatestSlot},
        mapping_expiry::join,
        mapping_reads::MappingReads,
        retention::Retention,
        store::{AssembledFragments, EntityStore, FragmentWrite, StoredUnit},
    },
    mapping_id::MappingId,
    store_write_strategy::StoreWriteStrategy,
};
use ahash::RandomState;
use cassiopeia_ir::source_position::SourcePosition;
use cassiopeia_mapping::source_reads::SourceReads;
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
use dashmap::DashMap;
use rayon::iter::{IntoParallelRefIterator, ParallelIterator};
use smallvec::SmallVec;
use std::sync::Arc;

/// One base id's slots, one per mapping that contributed to it.
///
/// An id is fed by one mapping in the common case and by a handful at most, so a linear scan finds a
/// mapping's slot faster than a hash would, and the inline capacity of one keeps the slots inside the
/// id's entry rather than in a table of their own on the heap.
type MappingSlots = SmallVec<[(MappingId, LatestSlot); 1]>;

/// Every slot stored for one base id, and the position of the earliest record any of them took.
#[derive(Debug)]
struct EntitySlots {
    /// The earliest position among the id's records, which places the id among the entities the
    /// store hands on.
    first: SourcePosition,
    /// The id's slots, one per mapping that contributed to it.
    slots: MappingSlots,
}

/// In-memory current-state entity store using [`DashMap`] for lock-free concurrent access.
///
/// Each base [`NgsiLdUri`] maps to one [`LatestSlot`] per mapping: a temporal mapping keeps, attribute by
/// attribute, the record observed last, a static mapping merges each input's records in the order of
/// the input and joins the inputs in the order of the manifest at assembly. This
/// is O(mappings) per id, so a temporal id's many observations never grow the stored footprint. Each
/// slot carries the expiry its records contribute, and the entity's own is joined from them at
/// assembly. The ids are handed on in the order of their first records. Keys compare by `NgsiLdUri`
/// equivalence, RFC 8141 section 3, the scheme-based rung of the RFC 3986 section 6 comparison
/// NGSI-LD clause 5.5.1 adopts, so ids differing only in case of the scheme or NID, in
/// percent-encoding hex case, or in r-, q- or f-components name one entity.
#[derive(Clone, Debug, Default)]
pub struct DashMapLatestEntityStore {
    scopes: ConcurrentScopes,
    /// Each id's slots are boxed, so the map's own table holds an id and a pointer per entry. Assembly
    /// visits the ids in the order of their first records, which is no order of the table, and a
    /// table of small entries keeps those visits in cache, while the boxes were allocated as the ids'
    /// first records arrived, close to the order assembly visits them in.
    data: Arc<DashMap<NgsiLdUri, Box<EntitySlots>, RandomState>>,
}

impl DashMapLatestEntityStore {
    /// Creates a new, empty in-memory current-state entity store.
    #[must_use]
    pub fn new() -> DashMapLatestEntityStore {
        DashMapLatestEntityStore::default()
    }
}

impl EntityStore for DashMapLatestEntityStore {
    fn write_strategy(&self) -> StoreWriteStrategy {
        StoreWriteStrategy::Concurrent
    }

    fn retention(&self) -> Retention {
        Retention::CurrentState
    }

    fn store_fragment(&self, write: FragmentWrite<'_>) -> Result<()> {
        let FragmentWrite {
            base_id,
            source_data,
            bindings,
            position,
            batch,
            mapping_id,
            ranking,
            scope,
            expires_at,
            reads,
            objects,
        } = write;

        // A repeated id is the common case: every later record of a mapping lands on a key that is
        // already present, so `get_mut` serves it without cloning an id the map would discard, and
        // only the first record of an id pays for an owned key.
        let incoming = IncomingRecord {
            data: source_data,
            bindings,
            position,
            batch,
            ranking,
            expires_at,
            objects,
        };
        let unplaced = match self.data.get_mut(&base_id) {
            Some(mut entity) => place(&mut entity, mapping_id, incoming, reads),
            None => Some(incoming),
        };
        if let Some(incoming) = unplaced {
            let mut entity = self.data.entry(base_id.clone()).or_insert_with(|| {
                Box::new(EntitySlots {
                    first: position,
                    slots: MappingSlots::new(),
                })
            });
            // A concurrent writer may have created the id between the miss and this insert, so the
            // slot is looked up again rather than assumed vacant.
            if let Some(incoming) = place(&mut entity, mapping_id, incoming, reads) {
                entity.slots.push((mapping_id, LatestSlot::new(incoming)));
            }
        }

        if let Some(scope) = scope {
            self.scopes.merge(base_id, scope);
        }
        Ok(())
    }

    fn get_entity_ids(&self) -> Result<Vec<NgsiLdUri>> {
        // Each shard is gathered on a thread of its own, so copying every id out costs a fraction of
        // a pass over the map, and the sort is parallel too.
        Ok(in_source_order(self.data.par_iter().map(|entry| (entry.first, entry.key().clone())).collect()))
    }

    fn assemble_entity(&self, base_id: &NgsiLdUri, mappings: &dyn MappingReads) -> Result<AssembledFragments> {
        // Draining rather than reading: the scan visits each id once and the store is destroyed
        // straight after, so the retained records are moved into the emit-unit instead of copied.
        let (expires_at, units) = match self.data.remove(base_id).map(|(_id, entity)| entity.slots) {
            Some(per_mapping) if !per_mapping.is_empty() => {
                let mut unit = StoredUnit::new();
                let mut expiries = Vec::with_capacity(per_mapping.len());
                for (mapping_id, slot) in per_mapping {
                    let reads = mappings.reads(mapping_id).ok_or_else(|| EntityStoreError::UnregisteredMapping {
                        entity: base_id.clone(),
                        mapping_id,
                    })?;
                    let (fragment, expiry) = slot.into_stored(reads).into_fragment(mapping_id, reads);
                    unit.push(fragment);
                    expiries.push(expiry);
                }
                // A stable join order keeps the assembled entity deterministic across runs.
                unit.sort_by_key(|fragment| fragment.mapping_id);
                (join(expiries), vec![unit])
            }
            _ => (None, Vec::new()),
        };
        let scope = self.scopes.get(base_id);
        Ok(AssembledFragments { scope, expires_at, units })
    }

    fn count(&self) -> usize {
        self.data.len()
    }

    fn unit_count(&self) -> usize {
        // Current-state assembly emits one unit per id.
        self.data.len()
    }

    fn clear(&self) -> Result<()> {
        self.scopes.clear();
        self.data.clear();
        Ok(())
    }

    fn destroy(&self) -> Result<()> {
        self.clear()
    }

    fn clone_box(&self) -> Box<dyn EntityStore> {
        Box::new(self.clone())
    }
}

/// Folds one record into an id's slot for its mapping, counting it among the records the mapping
/// resolved to the id, and moves the id's first position to the record's when it comes earlier.
///
/// Returns `None` once the record has been absorbed. Returns the record back when the mapping has no
/// slot yet, so the caller can insert it under a key it owns; handing it back rather than inserting
/// here keeps the owned-key clone on the one path that needs it.
fn place(entity: &mut EntitySlots, mapping_id: MappingId, incoming: IncomingRecord, reads: &SourceReads) -> Option<IncomingRecord> {
    entity.first = entity.first.min(incoming.position);
    let Some((_, slot)) = entity.slots.iter_mut().find(|(known, _)| *known == mapping_id) else {
        return Some(incoming);
    };
    slot.absorb(incoming, reads);
    None
}

#[cfg(test)]
mod tests {
    use crate::{
        entity_store::{
            dashmap_latest_store::DashMapLatestEntityStore,
            observations::RecordRanking,
            store::{
                EntityStore,
                FragmentWrite,
                tests::{
                    READS_EVERYTHING,
                    assert_expiry_follows_the_retained_record,
                    assert_hands_bindings_back_with_their_record,
                    assert_hands_ids_on_in_order_of_their_first_records,
                    assert_joins_expiries_across_mappings,
                    assert_joins_inputs_in_the_order_of_the_manifest,
                    assert_keeps_the_objects_of_the_records_its_rankings_hold,
                    assert_keeps_the_record_observed_last_whole_without_a_value,
                    assert_merges_scopes_per_id,
                    assert_ranks_a_dataset_two_declarations_name_as_one_instance,
                    assert_ranks_by_instant,
                    assert_ranks_each_named_instance_on_its_own,
                    assert_ranks_each_slot_on_its_own,
                    ranked,
                },
            },
        },
        mapping_id::MappingId,
        test_order::{ReadsEverything, next_batch, next_position},
    };
    use cassiopeia_mapping::template::record_bindings::RecordBindings;
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn urn(value: &str) -> NgsiLdUri {
        value.parse().unwrap()
    }

    #[test]
    fn the_bindings_of_a_record_come_back_with_it() {
        assert_hands_bindings_back_with_their_record(&DashMapLatestEntityStore::new());
    }

    #[test]
    fn scopes_from_every_fragment_of_an_id_are_merged() {
        assert_merges_scopes_per_id(&DashMapLatestEntityStore::new());
    }

    #[test]
    fn the_expiries_of_an_id_s_mappings_are_joined() {
        assert_joins_expiries_across_mappings(&DashMapLatestEntityStore::new());
    }

    #[test]
    fn a_mapping_s_expiry_follows_the_record_it_retains() {
        assert_expiry_follows_the_retained_record(&DashMapLatestEntityStore::new());
    }

    #[test]
    fn a_temporal_mapping_keeps_the_record_naming_the_latest_instant() {
        assert_ranks_by_instant(&DashMapLatestEntityStore::new());
    }

    #[test]
    fn each_slot_of_a_temporal_mapping_keeps_the_record_observed_last_in_it() {
        assert_ranks_each_slot_on_its_own(&DashMapLatestEntityStore::new());
    }

    #[test]
    fn the_objects_of_the_relationships_a_record_observes_stay_with_it_while_a_slot_holds_it() {
        assert_keeps_the_objects_of_the_records_its_rankings_hold(&DashMapLatestEntityStore::new());
    }

    #[test]
    fn each_instance_a_keyed_declaration_names_keeps_the_latest_record_naming_it() {
        assert_ranks_each_named_instance_on_its_own(&DashMapLatestEntityStore::new());
    }

    #[test]
    fn a_dataset_two_declarations_of_one_attribute_name_is_one_instance_from_the_latest_record_naming_it() {
        assert_ranks_a_dataset_two_declarations_name_as_one_instance(&DashMapLatestEntityStore::new());
    }

    #[test]
    fn a_shared_observed_at_keeps_the_record_observed_last_whole_without_a_value_it_lacks() {
        assert_keeps_the_record_observed_last_whole_without_a_value(&DashMapLatestEntityStore::new());
    }

    #[test]
    fn the_records_of_several_inputs_sharing_a_mapping_join_in_the_order_of_the_manifest() {
        assert_joins_inputs_in_the_order_of_the_manifest(&DashMapLatestEntityStore::new());
    }

    #[test]
    fn ids_are_handed_on_in_the_order_of_their_first_records() {
        assert_hands_ids_on_in_order_of_their_first_records(&DashMapLatestEntityStore::new());
    }

    fn write(base_id: &NgsiLdUri, data: serde_json::Value, mapping: u32, observed_at: Option<&str>) -> FragmentWrite<'static> {
        FragmentWrite {
            base_id: base_id.clone(),
            source_data: data.into(),
            bindings: RecordBindings::none(),
            position: next_position(),
            batch: next_batch(),
            mapping_id: MappingId::new(mapping),
            ranking: observed_at.map_or(RecordRanking::Unranked, ranked),
            scope: None,
            expires_at: None,
            reads: &READS_EVERYTHING,

            objects: Vec::new(),
        }
    }

    #[test]
    fn two_mappings_for_one_id_join_into_one_unit() {
        let store = DashMapLatestEntityStore::new();
        let id = urn("urn:ngsi-ld:Camera:1");
        let geometry = json!({"location": {"type": "Point"}});
        let state = json!({"on": true});

        store.store_fragment(write(&id, geometry, 1, None)).unwrap();
        store.store_fragment(write(&id, state, 2, None)).unwrap();

        let assembled = store.assemble_entity(&id, &ReadsEverything).unwrap();
        assert_eq!(assembled.units.len(), 1);
        assert_eq!(assembled.units[0].len(), 2);
    }

    #[test]
    fn three_mappings_for_one_id_all_survive_the_join_ordered_by_mapping_id() {
        // Three fragments spill the emit-unit's inline capacity of one onto the heap; the join must
        // still return every mapping's record, in ascending mapping-id order.
        let store = DashMapLatestEntityStore::new();
        let id = urn("urn:ngsi-ld:Camera:1");

        store.store_fragment(write(&id, json!({"third": 3}), 3, None)).unwrap();
        store.store_fragment(write(&id, json!({"first": 1}), 1, None)).unwrap();
        store.store_fragment(write(&id, json!({"second": 2}), 2, None)).unwrap();

        let assembled = store.assemble_entity(&id, &ReadsEverything).unwrap();
        assert_eq!(assembled.units.len(), 1);
        let unit = &assembled.units[0];
        assert_eq!(unit.len(), 3);
        assert_eq!(
            unit.iter().map(|fragment| fragment.mapping_id).collect::<Vec<MappingId>>(),
            vec![MappingId::new(1), MappingId::new(2), MappingId::new(3)]
        );
        assert_eq!(*unit[0].data, json!({"first": 1}));
        assert_eq!(*unit[2].data, json!({"third": 3}));
    }

    #[test]
    fn a_static_mapping_deep_merges_repeated_records() {
        let store = DashMapLatestEntityStore::new();
        let id = urn("urn:ngsi-ld:Camera:1");

        store.store_fragment(write(&id, json!({"a": 1}), 1, None)).unwrap();
        store.store_fragment(write(&id, json!({"b": 2}), 1, None)).unwrap();

        let assembled = store.assemble_entity(&id, &ReadsEverything).unwrap();
        assert_eq!(*assembled.units[0][0].data, json!({"a": 1, "b": 2}));
    }

    #[test]
    fn each_mapping_slot_counts_every_record_it_absorbed() {
        let store = DashMapLatestEntityStore::new();
        let id = urn("urn:ngsi-ld:Camera:1");

        store.store_fragment(write(&id, json!({"a": 1}), 1, None)).unwrap();
        store.store_fragment(write(&id, json!({"b": 2}), 1, None)).unwrap();
        store.store_fragment(write(&id, json!({"on": true}), 2, Some("2026-04-03T22:00:20Z"))).unwrap();
        store.store_fragment(write(&id, json!({"on": false}), 2, Some("2026-04-03T21:00:20Z"))).unwrap();
        store.store_fragment(write(&id, json!({"c": 3}), 3, None)).unwrap();

        let unit = &store.assemble_entity(&id, &ReadsEverything).unwrap().units[0];
        let counts: Vec<u64> = unit.iter().map(|fragment| fragment.records.get()).collect();
        // A stale observation is discarded yet still counted: it resolved to the id all the same.
        assert_eq!(counts, [2, 2, 1]);
    }

    #[test]
    fn a_slot_remembers_the_earliest_field_its_records_disagreed_on() {
        let store = DashMapLatestEntityStore::new();
        let id = urn("urn:ngsi-ld:Camera:1");

        store.store_fragment(write(&id, json!({"a": 1, "z": 1}), 1, None)).unwrap();
        store.store_fragment(write(&id, json!({"z": 2, "b": 2}), 1, None)).unwrap();
        store.store_fragment(write(&id, json!({"a": 3}), 1, None)).unwrap();
        store.store_fragment(write(&id, json!({"c": 1}), 2, None)).unwrap();
        store.store_fragment(write(&id, json!({"c": 1, "d": 4}), 2, None)).unwrap();

        let unit = &store.assemble_entity(&id, &ReadsEverything).unwrap().units[0];
        let conflicts: Vec<Option<String>> = unit.iter().map(|fragment| fragment.conflict.as_ref().map(ToString::to_string)).collect();
        assert_eq!(conflicts, [Some("a".to_string()), None]);
        assert_eq!(*unit[0].data, json!({"a": 1, "z": 1, "b": 2}));
    }

    #[test]
    fn one_unit_per_id_and_a_missing_id_assembles_to_nothing() {
        let store = DashMapLatestEntityStore::new();
        let id = urn("urn:ngsi-ld:Camera:1");
        store.store_fragment(write(&id, json!({"a": 1}), 1, None)).unwrap();

        assert_eq!(store.count(), 1);
        assert_eq!(store.unit_count(), 1);
        assert!(
            store
                .assemble_entity(&urn("urn:ngsi-ld:Camera:absent"), &ReadsEverything)
                .unwrap()
                .units
                .is_empty()
        );
    }

    #[test]
    fn assembly_drains_the_id_rather_than_copying_it_out() {
        let store = DashMapLatestEntityStore::new();
        let id = urn("urn:ngsi-ld:Camera:1");
        store.store_fragment(write(&id, json!({"a": 1}), 1, None)).unwrap();
        store.store_fragment(write(&id, json!({"b": 2}), 2, None)).unwrap();

        assert_eq!(store.assemble_entity(&id, &ReadsEverything).unwrap().units[0].len(), 2);

        // The retained records moved into the emit-unit, so the store holds no second copy.
        assert_eq!(store.count(), 0);
        assert!(store.assemble_entity(&id, &ReadsEverything).unwrap().units.is_empty());
    }
}
