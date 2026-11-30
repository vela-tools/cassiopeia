use crate::{
    entity_store::{
        concurrent_scopes::ConcurrentScopes,
        discarded_timestamps::DiscardedTimestamps,
        entity_order::in_source_order,
        error::Result,
        mapping_expiry::{MappingExpiry, join_observations},
        mapping_reads::MappingReads,
        retention::Retention,
        store::{AssembledFragment, AssembledFragments, EntityStore, FragmentWrite, RecordObject, StoredUnit},
    },
    store_write_strategy::StoreWriteStrategy,
};
use ahash::RandomState;
use cassiopeia_ir::{observed_records::RecordChoice, source_position::SourcePosition};
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
use dashmap::DashMap;
use rayon::iter::{IntoParallelRefIterator, ParallelIterator};
use smallvec::smallvec;
use std::{num::NonZeroU64, sync::Arc};

/// One stored observation, where its record stands in the source, and the entity `expiresAt` the
/// record declares.
#[derive(Debug)]
struct SeriesObservation {
    /// Where the observation's record stands in the run's sources.
    position: SourcePosition,
    /// The observation as assembly returns it.
    fragment: AssembledFragment,
    /// The expiry the observation's record declares.
    expires_at: MappingExpiry,
}

/// Every observation stored for one base id, and the position of the earliest of their records.
#[derive(Debug)]
struct SeriesEntry {
    /// The earliest position among the observations' records, which places the id among the
    /// entities the store hands on.
    first: SourcePosition,
    /// The observations, in the order they reached the store.
    observations: Vec<SeriesObservation>,
}

/// In-memory series entity store using [`DashMap`] for lock-free concurrent access.
///
/// Each base [`NgsiLdUri`] maps to an append-only list of every fragment stored for it. The resolver writes
/// a batch from many threads, so the list fills in whatever order they finish; each observation keeps
/// the position of its record, and assembly returns one emit-unit per observation in source order,
/// so a temporal id's observations each become a single-instance entity the fold stage later folds
/// into one `EntityTemporal` (ETSI GS CIM 009 v1.9.1 clause 5.2.20), keeping an attribute without
/// `observedAt` from the first record in the source. Each observation keeps the objects its own record
/// gave the relationships observed with it. The expiries the observations carry are joined into the
/// entity's, and the ids are handed on in the order of their first records.
#[derive(Clone, Debug, Default)]
pub struct DashMapSeriesEntityStore {
    scopes: ConcurrentScopes,
    data: Arc<DashMap<NgsiLdUri, SeriesEntry, RandomState>>,
}

impl DashMapSeriesEntityStore {
    /// Creates a new, empty in-memory series entity store.
    #[must_use]
    pub fn new() -> DashMapSeriesEntityStore {
        DashMapSeriesEntityStore::default()
    }
}

impl EntityStore for DashMapSeriesEntityStore {
    fn write_strategy(&self) -> StoreWriteStrategy {
        StoreWriteStrategy::Concurrent
    }

    fn retention(&self) -> Retention {
        Retention::Series
    }

    fn store_fragment(&self, write: FragmentWrite<'_>) -> Result<()> {
        let FragmentWrite {
            base_id,
            source_data,
            bindings,
            position,
            mapping_id,
            scope,
            expires_at,
            objects,
            ..
        } = write;
        // Every observation is kept on its own, so each stored fragment stands for exactly one record,
        // and holds that record's objects of the relationships observed with it.
        let observation = SeriesObservation {
            position,
            fragment: AssembledFragment {
                mapping_id,
                data: source_data,
                bindings,
                observed: None,
                records: NonZeroU64::MIN,
                conflict: None,
                discarded: DiscardedTimestamps::default(),
                objects: RecordObject::given_by(RecordChoice::Newest, objects).collect(),
            },
            expires_at: MappingExpiry::first(expires_at),
        };

        // Every observation after an id's first finds the key already present, which is the whole
        // shape of a series run. `get_mut` serves that case without cloning an id the map would only
        // discard, leaving the clone to the one insert per id that actually needs an owned key.
        let unplaced = match self.data.get_mut(&base_id) {
            Some(mut existing) => {
                existing.first = existing.first.min(position);
                existing.observations.push(observation);
                None
            }
            None => Some(observation),
        };
        if let Some(observation) = unplaced {
            // Another thread may have placed the id since the lookup above, so the entry is joined
            // rather than assumed new.
            let mut entry = self.data.entry(base_id.clone()).or_insert_with(|| SeriesEntry {
                first: position,
                observations: Vec::new(),
            });
            entry.first = entry.first.min(position);
            entry.observations.push(observation);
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

    fn assemble_entity(&self, base_id: &NgsiLdUri, _mappings: &dyn MappingReads) -> Result<AssembledFragments> {
        // Draining rather than reading: the scan visits each id once and the store is destroyed
        // straight after, so every stored record is moved into its emit-unit. Copying them here
        // instead would deep-clone the entire dataset a second time, on top of the copy the store
        // already holds.
        let mut observations = self.data.remove(base_id).map(|(_id, entry)| entry.observations).unwrap_or_default();
        // Records of one input mostly reach the store in source order, so one scan usually rules the
        // sort out. The sort is stable, so observations of one record keep the order they arrived in.
        if !observations.is_sorted_by_key(|observation| observation.position) {
            observations.sort_by_key(|observation| observation.position);
        }
        let expires_at = join_observations(observations.iter().map(|observation| (observation.fragment.mapping_id, observation.expires_at)));
        let units: Vec<StoredUnit> = observations.into_iter().map(|observation| smallvec![observation.fragment]).collect();
        let scope = self.scopes.get(base_id);
        Ok(AssembledFragments { scope, expires_at, units })
    }

    fn count(&self) -> usize {
        self.data.len()
    }

    fn unit_count(&self) -> usize {
        self.data.iter().map(|entry| entry.value().observations.len()).sum()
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

#[cfg(test)]
mod tests {
    use crate::{
        entity_store::{
            dashmap_series_store::DashMapSeriesEntityStore,
            store::{
                EntityStore,
                FragmentWrite,
                tests::{
                    READS_EVERYTHING,
                    assert_hands_bindings_back_with_their_record,
                    assert_hands_ids_on_in_order_of_their_first_records,
                    assert_joins_expiries_across_mappings,
                    assert_merges_scopes_per_id,
                    assert_series_hands_observations_on_in_source_order,
                    assert_series_keeps_each_observation_s_own_objects,
                    assert_series_keeps_the_furthest_expiry_per_mapping,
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
        assert_hands_bindings_back_with_their_record(&DashMapSeriesEntityStore::new());
    }

    #[test]
    fn scopes_from_every_fragment_of_an_id_are_merged() {
        assert_merges_scopes_per_id(&DashMapSeriesEntityStore::new());
    }

    #[test]
    fn the_expiries_of_an_id_s_mappings_are_joined() {
        assert_joins_expiries_across_mappings(&DashMapSeriesEntityStore::new());
    }

    #[test]
    fn an_id_s_observations_are_handed_on_in_source_order() {
        assert_series_hands_observations_on_in_source_order(&DashMapSeriesEntityStore::new());
    }

    #[test]
    fn ids_are_handed_on_in_the_order_of_their_first_records() {
        assert_hands_ids_on_in_order_of_their_first_records(&DashMapSeriesEntityStore::new());
    }

    #[test]
    fn a_mapping_s_observations_keep_their_furthest_expiry() {
        assert_series_keeps_the_furthest_expiry_per_mapping(&DashMapSeriesEntityStore::new());
    }

    #[test]
    fn each_observation_keeps_the_relationship_objects_of_its_own_record() {
        assert_series_keeps_each_observation_s_own_objects(&DashMapSeriesEntityStore::new());
    }

    fn write(base_id: &NgsiLdUri, data: serde_json::Value, observed_at: &str) -> FragmentWrite<'static> {
        FragmentWrite {
            base_id: base_id.clone(),
            source_data: data.into(),
            bindings: RecordBindings::none(),
            position: next_position(),
            batch: next_batch(),
            mapping_id: MappingId::new(1),
            ranking: ranked(observed_at),
            scope: None,
            expires_at: None,
            reads: &READS_EVERYTHING,
            objects: Vec::new(),
        }
    }

    #[test]
    fn three_observations_written_in_source_order_become_three_units_in_that_order() {
        let store = DashMapSeriesEntityStore::new();
        let id = urn("urn:ngsi-ld:Camera:1");
        let first = json!({"on": true, "ts": "2026-04-03T22:00:20Z"});
        let second = json!({"on": false, "ts": "2026-04-03T22:05:20Z"});
        let third = json!({"on": true, "ts": "2026-04-03T22:10:20Z"});

        store.store_fragment(write(&id, first.clone(), "2026-04-03T22:00:20Z")).unwrap();
        store.store_fragment(write(&id, second.clone(), "2026-04-03T22:05:20Z")).unwrap();
        store.store_fragment(write(&id, third.clone(), "2026-04-03T22:10:20Z")).unwrap();
        assert_eq!(store.count(), 1);
        assert_eq!(store.unit_count(), 3);

        let assembled = store.assemble_entity(&id, &ReadsEverything).unwrap();
        assert_eq!(assembled.units.len(), 3);
        assert_eq!(*assembled.units[0][0].data, first);
        assert_eq!(*assembled.units[1][0].data, second);
        assert_eq!(*assembled.units[2][0].data, third);
    }

    #[test]
    fn every_stored_observation_stands_for_exactly_one_record_and_has_nothing_to_disagree_with() {
        let store = DashMapSeriesEntityStore::new();
        let id = urn("urn:ngsi-ld:Camera:1");

        store.store_fragment(write(&id, json!({"on": true}), "2026-04-03T22:00:20Z")).unwrap();
        store.store_fragment(write(&id, json!({"on": false}), "2026-04-03T22:05:20Z")).unwrap();

        let assembled = store.assemble_entity(&id, &ReadsEverything).unwrap();
        assert!(
            assembled
                .units
                .iter()
                .flatten()
                .all(|fragment| fragment.records.get() == 1 && fragment.conflict.is_none())
        );
    }

    #[test]
    fn assembly_drains_the_id_rather_than_copying_it_out() {
        let store = DashMapSeriesEntityStore::new();
        let id = urn("urn:ngsi-ld:Camera:1");
        store.store_fragment(write(&id, json!({"on": true}), "2026-04-03T22:00:20Z")).unwrap();
        store.store_fragment(write(&id, json!({"on": false}), "2026-04-03T22:05:20Z")).unwrap();

        assert_eq!(store.assemble_entity(&id, &ReadsEverything).unwrap().units.len(), 2);

        // The records moved into the emit-units, so nothing is left holding a second copy.
        assert_eq!(store.count(), 0);
        assert_eq!(store.unit_count(), 0);
        assert!(store.assemble_entity(&id, &ReadsEverything).unwrap().units.is_empty());
    }

    #[test]
    fn a_second_observation_appends_without_re_inserting_the_id() {
        // The append path takes `get_mut` rather than `entry`, so this covers that both paths land
        // the fragment under the same key and in arrival order.
        let store = DashMapSeriesEntityStore::new();
        let id = urn("urn:ngsi-ld:Camera:1");
        store.store_fragment(write(&id, json!({"seq": 1}), "2026-04-03T22:00:20Z")).unwrap();
        store.store_fragment(write(&id, json!({"seq": 2}), "2026-04-03T22:05:20Z")).unwrap();
        store.store_fragment(write(&id, json!({"seq": 3}), "2026-04-03T22:10:20Z")).unwrap();

        assert_eq!(store.count(), 1);
        let assembled = store.assemble_entity(&id, &ReadsEverything).unwrap();
        let sequence: Vec<i64> = assembled
            .units
            .iter()
            .filter_map(|unit| unit.first().and_then(|fragment| fragment.data.get("seq")?.as_i64()))
            .collect();
        assert_eq!(sequence, vec![1, 2, 3]);
    }

    #[test]
    fn get_entity_ids_returns_one_entry_per_base_id() {
        let store = DashMapSeriesEntityStore::new();
        let id = urn("urn:ngsi-ld:Camera:1");
        store.store_fragment(write(&id, json!({"on": true}), "2026-04-03T22:00:20Z")).unwrap();
        store.store_fragment(write(&id, json!({"on": false}), "2026-04-03T22:05:20Z")).unwrap();

        assert_eq!(store.get_entity_ids().unwrap(), vec![id]);
    }
}
