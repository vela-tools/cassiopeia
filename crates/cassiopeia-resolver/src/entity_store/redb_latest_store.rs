use crate::{
    entity_store::{
        error::{EntityStoreError, Result},
        latest_slot::{IncomingRecord, LatestSlot},
        mapping_expiry::join,
        mapping_reads::MappingReads,
        redb_database::RedbDatabase,
        redb_key::{distinct_id_count, make_prefix, prefix_end},
        redb_scope::{PendingScopes, SCOPES_TABLE, read_scope},
        redb_slot_value::{EncodedInputs, decode_slot, decoded, encode_slot, joined, slot_first, undecoded},
        redb_source_order::{for_each_id_chunk_in_source_order, ids_in_source_order},
        retention::Retention,
        store::{AssembledFragments, EntityStore, FragmentWrite, StoredUnit},
    },
    mapping_id::MappingId,
    store_action::StoreAction,
    store_write_strategy::StoreWriteStrategy,
};
use ahash::AHashMap;
use cassiopeia_ir::source_position::SourcePosition;
use cassiopeia_mapping::source_reads::SourceReads;
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
use redb::{Durability, ReadableDatabase, ReadableTable, TableDefinition};
use smallvec::SmallVec;
use std::collections::hash_map::Entry;

const DATA_TABLE: TableDefinition<&[u8], &[u8]> = TableDefinition::new("data");

/// Persistent disk-backed current-state entity store using [redb](https://docs.rs/redb).
///
/// Each mapping's [`LatestSlot`] for a base id lives under the key `{base_id}\x1F{mapping_id_be}`,
/// encoded with `rmp-serde` behind the position of the first record the mapping resolved to the id.
/// A batch reads each key once, folds the batch's records into the slot by the current-state rule (a
/// temporal mapping keeps, attribute by attribute, the record observed last, a static mapping merges
/// each input's records in the order of the input), and commits once. A static mapping's slot keeps
/// each input's merge encoded on its own, and a batch decodes only the merges of the inputs its
/// records come from, writing the others back as it read them. The whole batch is in hand, so every
/// slot it touched is sealed before it is written back. Assembly prefix-scans a base id's keys into
/// one joined emit-unit, joining a static mapping's inputs in the order of the manifest and the expiry
/// each key carries into the entity's. The ids are handed on in the order of their first records.
/// Durability is `Durability::None`: the database lives in a temporary directory cleaned up at the
/// end of the run, so fsync would be pure waste.
#[derive(Debug, Clone)]
pub struct RedbLatestEntityStore {
    db: RedbDatabase,
}

impl RedbLatestEntityStore {
    /// Creates a new redb-backed current-state entity store in a temporary directory.
    ///
    /// # Errors
    ///
    /// Returns [`EntityStoreError`](crate::entity_store::error::EntityStoreError) when the temporary
    /// directory or the database file cannot be created.
    pub fn new() -> Result<RedbLatestEntityStore> {
        let db = RedbDatabase::open("entities.redb")?;
        db.init_tables(&[DATA_TABLE, SCOPES_TABLE])?;
        Ok(RedbLatestEntityStore { db })
    }

    fn make_key(base_id: &NgsiLdUri, mapping_id: MappingId) -> Vec<u8> {
        let mut key = make_prefix(base_id);
        key.extend_from_slice(&mapping_id.as_u32().to_be_bytes());
        key
    }
}

/// One `(base id, mapping)` key's slot within a batch, with the read set of the mapping it seals with.
struct BatchSlot<'a> {
    /// The key's slot and the position of the first record it took, seeded from disk; `None` until a
    /// record has landed on it.
    slot: Option<(SourcePosition, LatestSlot)>,
    /// The merges of the slot's inputs that no record of the batch has reached yet, as they were read
    /// from disk.
    untouched: EncodedInputs,
    /// The read set of the mapping, from the batch's writes.
    reads: &'a SourceReads,
}

impl EntityStore for RedbLatestEntityStore {
    fn write_strategy(&self) -> StoreWriteStrategy {
        StoreWriteStrategy::TransactionalBatch
    }

    fn retention(&self) -> Retention {
        Retention::CurrentState
    }

    fn store_fragment(&self, write: FragmentWrite<'_>) -> Result<()> {
        self.store_fragment_batch(vec![write])
    }

    fn store_fragment_batch(&self, fragments: Vec<FragmentWrite<'_>>) -> Result<()> {
        if fragments.is_empty() {
            return Ok(());
        }

        // A batch touches at most one key per write, so sizing the map for every write up front spares
        // it the rehashes that would move each slot several times as it grows.
        let mut grouped: AHashMap<Vec<u8>, BatchSlot<'_>> = AHashMap::with_capacity(fragments.len());
        let mut pending_scopes = PendingScopes::default();

        let mut write_txn = self
            .db
            .database()
            .begin_write()
            .map_err(|e| self.db.err(e.into(), StoreAction::BeginTransaction))?;
        write_txn
            .set_durability(Durability::None)
            .map_err(|e| self.db.err(e.into(), StoreAction::SetDurability))?;

        {
            let mut data_table = write_txn.open_table(DATA_TABLE).map_err(|e| self.db.err(e.into(), StoreAction::OpenTable))?;
            let mut scope_table = write_txn.open_table(SCOPES_TABLE).map_err(|e| self.db.err(e.into(), StoreAction::OpenTable))?;

            for write in fragments {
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
                let key = Self::make_key(&base_id, mapping_id);
                let entry = match grouped.entry(key) {
                    Entry::Occupied(occupied) => occupied.into_mut(),
                    Entry::Vacant(vacant) => {
                        // Seed the accumulator from disk once per key.
                        let existing = data_table.get(vacant.key().as_slice()).map_err(|e| self.db.err(e.into(), StoreAction::Read))?;
                        let (slot, untouched) = match existing {
                            Some(guard) => {
                                let (first, stored) = decode_slot(guard.value())?;
                                let (stored, untouched) = undecoded(stored);
                                (Some((first, LatestSlot::from_stored(stored, batch))), untouched)
                            }
                            None => (None, EncodedInputs::new()),
                        };
                        vacant.insert(BatchSlot { slot, untouched, reads })
                    }
                };

                let incoming = IncomingRecord {
                    data: source_data,
                    bindings,
                    position,
                    batch,
                    ranking,
                    expires_at,
                    objects,
                };
                match &mut entry.slot {
                    Some((first, slot)) => {
                        // A record of an input the batch has not reached yet takes that input's merge
                        // back first, decoding it now and only now.
                        if let Some(at) = entry.untouched.iter().position(|encoded| encoded.input() == position.input()) {
                            slot.restore_input(entry.untouched.remove(at).decode()?, batch);
                        }
                        *first = (*first).min(position);
                        slot.absorb(incoming, reads);
                    }
                    None => entry.slot = Some((position, LatestSlot::new(incoming))),
                }
                if let Some(scope) = scope {
                    pending_scopes.add(&base_id, scope);
                }
            }

            for (key, BatchSlot { slot, untouched, reads }) in grouped {
                if let Some((first, slot)) = slot {
                    // Every record of the batch is in, so the slot is written back with them merged,
                    // beside the inputs the batch did not reach.
                    let bytes = encode_slot(first, &joined(slot.into_stored(reads), untouched)?)?;
                    data_table
                        .insert(key.as_slice(), bytes.as_slice())
                        .map_err(|e| self.db.err(e.into(), StoreAction::Insert))?;
                }
            }

            pending_scopes.flush(&mut scope_table, &self.db)?;
        }

        write_txn.commit().map_err(|e| self.db.err(e.into(), StoreAction::CommitTransaction))?;
        Ok(())
    }

    fn get_entity_ids(&self) -> Result<Vec<NgsiLdUri>> {
        ids_in_source_order(&self.db, DATA_TABLE, |_key, value| slot_first(value))
    }

    fn for_each_entity_id_chunk(&self, chunk_size: usize, callback: &mut dyn FnMut(Vec<NgsiLdUri>) -> Result<()>) -> Result<()> {
        // Every slot leads with the position of its first record, so one scan over the slots gathers
        // every id with the earliest of its slots' positions, and a sort puts them in that order.
        // Listing the ids takes this scan whatever their order, so storing a slot costs nothing more,
        // where an index kept in source order would cost a write for every entity as it is stored.
        for_each_id_chunk_in_source_order(&self.db, DATA_TABLE, |_key, value| slot_first(value), chunk_size, callback)
    }

    fn assemble_entity(&self, base_id: &NgsiLdUri, mappings: &dyn MappingReads) -> Result<AssembledFragments> {
        let prefix = make_prefix(base_id);
        let end = prefix_end(&prefix);

        let read_txn = self
            .db
            .database()
            .begin_read()
            .map_err(|e| self.db.err(e.into(), StoreAction::BeginTransaction))?;
        let data_table = read_txn.open_table(DATA_TABLE).map_err(|e| self.db.err(e.into(), StoreAction::OpenTable))?;
        let scope_table = read_txn.open_table(SCOPES_TABLE).map_err(|e| self.db.err(e.into(), StoreAction::OpenTable))?;

        let mut unit: StoredUnit = SmallVec::new();
        let mut expiries = SmallVec::<[_; 1]>::new();
        for entry in data_table
            .range(prefix.as_slice()..end.as_slice())
            .map_err(|e| self.db.err(e.into(), StoreAction::Iterate))?
        {
            let (key, value) = entry.map_err(|e| self.db.err(e.into(), StoreAction::Iterate))?;
            // Every batch writes the slots it touched back with each input's records merged, while
            // the inputs are joined only now, once no record of an earlier input can still arrive,
            // which takes the mapping's read set.
            let mapping_id = mapping_id_of(key.value());
            let reads = mappings.reads(mapping_id).ok_or_else(|| EntityStoreError::UnregisteredMapping {
                entity: base_id.clone(),
                mapping_id,
            })?;
            let (_first, stored) = decode_slot(value.value())?;
            let (fragment, expiry) = decoded(stored)?.into_fragment(mapping_id, reads);
            expiries.push(expiry);
            unit.push(fragment);
        }

        // The prefix scan already returns each mapping in big-endian id order, so the joined unit is
        // deterministic without an extra sort.
        let units = if unit.is_empty() { Vec::new() } else { vec![unit] };
        let scope = read_scope(&scope_table, base_id, &self.db)?;
        let expires_at = join(expiries);

        Ok(AssembledFragments { scope, expires_at, units })
    }

    fn count(&self) -> usize {
        distinct_id_count(&self.db, DATA_TABLE)
    }

    fn unit_count(&self) -> usize {
        // Current-state assembly emits one unit per id.
        distinct_id_count(&self.db, DATA_TABLE)
    }

    fn clear(&self) -> Result<()> {
        let mut write_txn = self
            .db
            .database()
            .begin_write()
            .map_err(|e| self.db.err(e.into(), StoreAction::BeginTransaction))?;
        write_txn
            .set_durability(Durability::None)
            .map_err(|e| self.db.err(e.into(), StoreAction::SetDurability))?;
        {
            let _ = write_txn
                .delete_table(DATA_TABLE)
                .map_err(|e| self.db.err(e.into(), StoreAction::DeleteTable))?;
            let _ = write_txn
                .delete_table(SCOPES_TABLE)
                .map_err(|e| self.db.err(e.into(), StoreAction::DeleteTable))?;
            write_txn.open_table(DATA_TABLE).map_err(|e| self.db.err(e.into(), StoreAction::CreateTable))?;
            write_txn
                .open_table(SCOPES_TABLE)
                .map_err(|e| self.db.err(e.into(), StoreAction::CreateTable))?;
        }
        write_txn.commit().map_err(|e| self.db.err(e.into(), StoreAction::CommitTransaction))?;
        Ok(())
    }

    fn destroy(&self) -> Result<()> {
        self.db.remove_files();
        Ok(())
    }

    fn clone_box(&self) -> Box<dyn EntityStore> {
        Box::new(self.clone())
    }
}

impl Drop for RedbLatestEntityStore {
    fn drop(&mut self) {
        self.db.remove_files();
    }
}

/// The mapping id a key ends in: the four big-endian bytes after the base id and its separator.
fn mapping_id_of(key: &[u8]) -> MappingId {
    let id = key
        .get(key.len().saturating_sub(4)..)
        .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
        .map_or(0, u32::from_be_bytes);
    MappingId::new(id)
}

#[cfg(test)]
mod tests {
    use crate::{
        entity_store::{
            observations::RecordRanking,
            redb_latest_store::RedbLatestEntityStore,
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
        assert_hands_bindings_back_with_their_record(&RedbLatestEntityStore::new().unwrap());
    }

    #[test]
    fn scopes_from_every_fragment_of_an_id_are_merged() {
        assert_merges_scopes_per_id(&RedbLatestEntityStore::new().unwrap());
    }

    #[test]
    fn the_expiries_of_an_id_s_mappings_are_joined() {
        assert_joins_expiries_across_mappings(&RedbLatestEntityStore::new().unwrap());
    }

    #[test]
    fn a_mapping_s_expiry_follows_the_record_it_retains() {
        assert_expiry_follows_the_retained_record(&RedbLatestEntityStore::new().unwrap());
    }

    #[test]
    fn a_temporal_mapping_keeps_the_record_naming_the_latest_instant() {
        assert_ranks_by_instant(&RedbLatestEntityStore::new().unwrap());
    }

    #[test]
    fn each_slot_of_a_temporal_mapping_keeps_the_record_observed_last_in_it() {
        assert_ranks_each_slot_on_its_own(&RedbLatestEntityStore::new().unwrap());
    }

    #[test]
    fn the_objects_of_the_relationships_a_record_observes_stay_with_it_while_a_slot_holds_it() {
        assert_keeps_the_objects_of_the_records_its_rankings_hold(&RedbLatestEntityStore::new().unwrap());
    }

    #[test]
    fn each_instance_a_keyed_declaration_names_keeps_the_latest_record_naming_it() {
        assert_ranks_each_named_instance_on_its_own(&RedbLatestEntityStore::new().unwrap());
    }

    #[test]
    fn a_dataset_two_declarations_of_one_attribute_name_is_one_instance_from_the_latest_record_naming_it() {
        assert_ranks_a_dataset_two_declarations_name_as_one_instance(&RedbLatestEntityStore::new().unwrap());
    }

    #[test]
    fn a_shared_observed_at_keeps_the_record_observed_last_whole_without_a_value_it_lacks() {
        assert_keeps_the_record_observed_last_whole_without_a_value(&RedbLatestEntityStore::new().unwrap());
    }

    #[test]
    fn the_records_of_several_inputs_sharing_a_mapping_join_in_the_order_of_the_manifest() {
        assert_joins_inputs_in_the_order_of_the_manifest(&RedbLatestEntityStore::new().unwrap());
    }

    #[test]
    fn ids_are_handed_on_in_the_order_of_their_first_records() {
        assert_hands_ids_on_in_order_of_their_first_records(&RedbLatestEntityStore::new().unwrap());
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
        let store = RedbLatestEntityStore::new().unwrap();
        let id = urn("urn:ngsi-ld:Camera:1");
        let geometry = json!({"location": {"type": "Point"}});
        let state = json!({"on": true});

        store
            .store_fragment_batch(vec![write(&id, geometry, 1, None), write(&id, state, 2, None)])
            .unwrap();

        let assembled = store.assemble_entity(&id, &ReadsEverything).unwrap();
        assert_eq!(assembled.units.len(), 1);
        assert_eq!(assembled.units[0].len(), 2);
        assert_eq!(store.count(), 1);
        assert_eq!(store.get_entity_ids().unwrap(), vec![id]);
    }

    #[test]
    fn each_mapping_slot_counts_every_record_across_and_within_batches() {
        let store = RedbLatestEntityStore::new().unwrap();
        let id = urn("urn:ngsi-ld:Camera:1");

        store.store_fragment(write(&id, json!({"a": 1}), 1, None)).unwrap();
        store
            .store_fragment_batch(vec![
                write(&id, json!({"b": 2}), 1, None),
                write(&id, json!({"c": 3}), 1, None),
                write(&id, json!({"on": true}), 2, Some("2026-04-03T22:00:20Z")),
            ])
            .unwrap();
        store.store_fragment(write(&id, json!({"on": false}), 2, Some("2026-04-03T21:00:20Z"))).unwrap();

        let unit = &store.assemble_entity(&id, &ReadsEverything).unwrap().units[0];
        let counts: Vec<u64> = unit.iter().map(|fragment| fragment.records.get()).collect();
        assert_eq!(counts, [3, 2]);
        assert_eq!(*unit[0].data, json!({"a": 1, "b": 2, "c": 3}));
        assert_eq!(*unit[1].data, json!({"on": true}));
    }

    #[test]
    fn a_slot_remembers_the_earliest_field_its_records_disagreed_on_across_batches() {
        let store = RedbLatestEntityStore::new().unwrap();
        let id = urn("urn:ngsi-ld:Camera:1");

        store.store_fragment(write(&id, json!({"a": 1, "z": 1}), 1, None)).unwrap();
        store.store_fragment(write(&id, json!({"z": 2}), 1, None)).unwrap();
        store
            .store_fragment_batch(vec![write(&id, json!({"b": 2}), 1, None), write(&id, json!({"a": 3}), 1, None)])
            .unwrap();
        store.store_fragment(write(&id, json!({"c": 1}), 2, None)).unwrap();
        store.store_fragment(write(&id, json!({"c": 1}), 2, None)).unwrap();

        let unit = &store.assemble_entity(&id, &ReadsEverything).unwrap().units[0];
        let conflicts: Vec<Option<String>> = unit.iter().map(|fragment| fragment.conflict.as_ref().map(ToString::to_string)).collect();
        assert_eq!(conflicts, [Some("a".to_string()), None]);
        assert_eq!(*unit[0].data, json!({"a": 1, "z": 1, "b": 2}));
    }

    #[test]
    fn a_static_mapping_deep_merges_across_batches() {
        let store = RedbLatestEntityStore::new().unwrap();
        let id = urn("urn:ngsi-ld:Camera:1");

        store.store_fragment(write(&id, json!({"a": 1}), 1, None)).unwrap();
        store.store_fragment(write(&id, json!({"b": 2}), 1, None)).unwrap();

        let assembled = store.assemble_entity(&id, &ReadsEverything).unwrap();
        assert_eq!(*assembled.units[0][0].data, json!({"a": 1, "b": 2}));
    }
}
