//! Reading stored fragments back out as assembled entities.
//!
//! This is the [`EntitySource`] half of [`FragmentResolver`]: everything the write path put into the
//! stores comes back through here, joined per base id and streamed out in id order. The two halves
//! are separate concerns that change for unrelated reasons, so they live apart.

use crate::{
    assembly_losses::AssemblyLosses,
    entity_source::EntitySource,
    entity_store::{
        merge::first_conflict,
        store::{AssembledFragments as StoredUnits, StoredUnit},
    },
    error::{ResolverError, Result},
    field_path::FieldPath,
    fragment_resolver::FragmentResolver,
    id_assembly::{DiscardedRecords, IdAssembly, MappingDiscards},
    mapping_id::MappingId,
    mapping_registry::BoundMapping,
    record_merge::RecordMerge,
    registered_mappings::RegisteredMappings,
    types_join::TypesJoin,
};
use cassiopeia_ir::{
    assembled_entity::{AssembledEntity, AssembledFragment, AssembledFragments},
    entity_relationships::EntityRelationships,
    relationship_key::RelationshipKey,
    relationship_object::RelationshipObject,
};
use cassiopeia_mapping::compiled::compiled_entity_template::CompiledEntityTemplate;
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
use indexmap::IndexMap;
use rayon::prelude::*;
use smallvec::SmallVec;
use std::{
    collections::HashSet,
    mem,
    num::NonZeroU64,
    ops::ControlFlow,
    sync::Arc,
    time::{Duration, Instant},
};

/// The objects of an entity's relationships under the key each was minted under, each key's targets
/// in the order of the source.
///
/// The keys hold dataset URIs records rendered, so the map keeps the standard library's seeded
/// hasher.
type KeyedObjects = IndexMap<RelationshipKey, Vec<NgsiLdUri>>;

/// Every distinct mapping, with the reading it reads records with, that one base id's stored
/// fragments were produced by, paired with its id and with how many records it contributed to the id.
///
/// One entry in the common case, at most one per mapping contributing to the id, so a linear scan
/// beats any map and the inline capacity keeps the table off the heap.
type MappingTable<'mappings> = SmallVec<[(MappingId, &'mappings BoundMapping, NonZeroU64); 1]>;

/// What one assembly scan spent its time on.
#[derive(Debug, Clone, Copy, Default)]
pub struct AssemblyTiming {
    /// Wall time spent assembling chunks, summed across the scan.
    ///
    /// The assembly runs on rayon workers, so this is the driving thread's view of how long the
    /// parallel chunks took, not the CPU time they consumed. A per-thread CPU clock read on the
    /// driving thread cannot see the workers, which is why the assembler stage reports service time
    /// with no CPU time beside it.
    pub assembly: Duration,
}

impl FragmentResolver {
    /// The relationship edges joined across the records of one base id, by the key each was minted
    /// under, each key's targets in the order of the source.
    fn joined_relationships(&self, base_id: &NgsiLdUri) -> Result<KeyedObjects> {
        self.relationship_store
            .assemble_relationships(base_id)?
            .into_iter()
            .map(|(key, targets)| Ok((key.parse::<RelationshipKey>()?, targets)))
            .collect()
    }

    /// The relationships of one emit-unit: the objects `joined` across the id's records, then,
    /// fragment by fragment, the objects `kept` from the records the unit's observed relationships
    /// were kept from, split by the key each was minted under (see [`EntityRelationships`]).
    ///
    /// A fragment keeps each observed relationship's objects from one record, and those of a key
    /// naming a dataset, which a declaration keyed by the `datasetId` each record renders mints, from
    /// the record that dataset's instance was kept from, so its own repeats of a target stay, as the
    /// relationship store keeps one record's (ETSI GS CIM 009 v1.9.1 clause 4.5.22), while a target
    /// the key already holds from the records joined, or from an earlier fragment, is left out.
    fn unit_relationships(mut joined: KeyedObjects, kept: Vec<Vec<RelationshipObject>>) -> EntityRelationships {
        for fragment in kept {
            let mut given = KeyedObjects::default();
            for object in fragment {
                let (key, target) = object.into_parts();
                given.entry(key).or_default().push(target);
            }
            for (key, targets) in given {
                let known = joined.entry(key).or_default();
                if known.is_empty() {
                    *known = targets;
                } else {
                    let earlier: HashSet<&NgsiLdUri> = known.iter().collect();
                    let fresh: Vec<NgsiLdUri> = targets.into_iter().filter(|target| !earlier.contains(target)).collect();
                    known.extend(fresh);
                }
            }
        }
        joined.into_iter().collect()
    }

    /// Resolves each distinct mapping id across one base id's stored units into its mapping in
    /// `mappings`, summing the records each contributed.
    ///
    /// A series id repeats a single mapping id across every observation it holds, so the mapping is
    /// looked up once per distinct id rather than once per fragment. An id `mappings` does not hold
    /// is a corrupt store, reported as the entity having no configuration. A current-state unit holds
    /// one fragment per mapping, each counting the records folded into it, and a series id one
    /// single-record unit per observation, so the sum is the mapping's record count whichever store
    /// kept them.
    fn resolve_unit_mappings<'mappings>(units: &[StoredUnit], base_id: &NgsiLdUri, mappings: &'mappings RegisteredMappings) -> Result<MappingTable<'mappings>> {
        let mut resolved = MappingTable::new();
        for stored in units.iter().flatten() {
            if let Some((_, _, records)) = resolved.iter_mut().find(|(known, _, _)| *known == stored.mapping_id) {
                *records = records.saturating_add(stored.records.get());
                continue;
            }
            let bound = mappings
                .get(stored.mapping_id)
                .ok_or_else(|| ResolverError::MissingConfigForEntity { entity: base_id.clone() })?;
            resolved.push((stored.mapping_id, bound, stored.records));
        }
        Ok(resolved)
    }

    /// The earliest field `mapping` reads on which the records it contributed to an id, under
    /// `mapping_id`, disagreed.
    ///
    /// A current-state store holds one fragment per mapping that already merged its records and kept
    /// where they disagreed. A series store holds every record apart, so they are merged here, by the
    /// same rule the current-state store applies; the answer does not depend on their order.
    fn conflict_of(mapping_id: MappingId, mapping: &CompiledEntityTemplate, units: &[StoredUnit]) -> Option<FieldPath> {
        let mut fragments = units.iter().flatten().filter(|stored| stored.mapping_id == mapping_id);
        let first = fragments.next()?;
        match fragments.next() {
            // The slot's own record of its conflict is copied out because the fragment it lives on is
            // still to be moved into its emit-unit.
            None => first.conflict.clone(),
            Some(_) => first_conflict(
                units
                    .iter()
                    .flatten()
                    .filter(|stored| stored.mapping_id == mapping_id)
                    .map(|stored| &*stored.data),
                mapping.source_reads(),
            ),
        }
    }

    /// How many ids to assemble per chunk so that one chunk yields roughly `batch_size` emit-units.
    ///
    /// Chunking by id alone is wrong whenever an id carries many units: a series run holding a
    /// thousand observations per id would materialise a thousand times `batch_size` entities before
    /// emitting any of them, so nothing downstream starts until assembly has finished and peak memory
    /// grows to the whole assembled dataset. Sizing the chunk by the units it will produce is what
    /// makes phase 2 actually pipeline.
    fn id_chunk_size(&self, batch_size: usize) -> usize {
        let id_count = self.entity_store.count();
        let units_per_id = self.entity_store.unit_count().div_ceil(id_count.max(1));
        batch_size.div_ceil(units_per_id.max(1)).max(1)
    }
}

impl FragmentResolver {
    /// Assembles `base_id` as [`assemble`](EntitySource::assemble) does, reading the mappings its
    /// fragments name from `mappings`, which one scan takes once rather than locking the registry for
    /// every id.
    pub(crate) fn assemble_with(&self, base_id: &NgsiLdUri, mappings: &RegisteredMappings) -> Result<IdAssembly> {
        let StoredUnits { scope, expires_at, mut units } = self.entity_store.assemble_entity(base_id, mappings)?;
        if units.is_empty() {
            return Err(ResolverError::MissingConfigForEntity { entity: base_id.clone() });
        }

        // Assembly drains the store: `drive_assembly` visits each base id exactly once and destroys
        // the stores immediately afterwards, so nothing needs the id's fragments again. Each stored
        // relationship key was built from names validated as NGSI-LD names and datasets validated as
        // URIs, so re-validating on the way back surfaces a corrupt key as an error.
        let mut relationships = self.joined_relationships(base_id)?;
        let mut scope = scope;

        // Resolved once per distinct mapping id rather than once per fragment: every observation of a
        // series id names the same mapping.
        let resolved = Self::resolve_unit_mappings(&units, base_id, mappings)?;
        // Only a mapping whose disagreements are reported is asked for them, which keeps the merge a
        // series store would otherwise need off every temporal id.
        let merge = RecordMerge::among(
            base_id,
            resolved.iter().map(|(mapping_id, bound, records)| {
                let mapping = bound.template();
                let conflict = if RecordMerge::counts_records_of(mapping) {
                    Self::conflict_of(*mapping_id, mapping, &units)
                } else {
                    None
                };
                (mapping.as_ref(), *records, conflict)
            }),
        );

        // Every unit of the id is of every typing its templates declare, whichever store holds it.
        let joined = TypesJoin::among(base_id, resolved.iter().map(|(_, bound, _)| bound.template().as_ref()));

        // Taken before the fragments move into their emit-units: the store counted each discard on
        // the slot of the mapping that discarded it.
        let mut discarded = DiscardedRecords::new();
        for stored in units.iter_mut().flatten().filter(|stored| !stored.discarded.is_empty()) {
            let (_, bound, _) = resolved
                .iter()
                .find(|(known, _, _)| *known == stored.mapping_id)
                .ok_or_else(|| ResolverError::MissingConfigForEntity { entity: base_id.clone() })?;
            discarded.push(MappingDiscards {
                mapping_id: stored.mapping_id,
                // The tally of a discard outlives the id's assembly; only a slot that discarded
                // something pays for the handle.
                mapping: Arc::clone(bound.template()),
                discarded: mem::take(&mut stored.discarded),
            });
        }

        let unit_count = units.len();
        let mut entities = Vec::with_capacity(unit_count);
        for (index, unit) in units.into_iter().enumerate() {
            let mut fragments: SmallVec<[AssembledFragment; 1]> = SmallVec::with_capacity(unit.len());
            let mut kept = Vec::new();
            for stored in unit {
                let (_, bound, _) = resolved
                    .iter()
                    .find(|(known, _, _)| *known == stored.mapping_id)
                    .ok_or_else(|| ResolverError::MissingConfigForEntity { entity: base_id.clone() })?;
                // Each fragment owns handles on its mapping and reading, which only bumps their
                // reference counts.
                let fragment = AssembledFragment::new(
                    stored.data,
                    stored.bindings,
                    stored.observed,
                    Arc::clone(bound.template()),
                    bound.reading().clone(),
                );
                kept.push(
                    stored
                        .objects
                        .into_iter()
                        .filter(|given| fragment.takes_objects(given.object.key(), given.record))
                        .map(|given| given.object)
                        .collect(),
                );
                fragments.push(fragment);
            }

            // Relationships, scope, and expiry render on every unit; a unit's mappings pick up only the
            // relationships they declare. Every unit takes the relationships joined across the id's
            // records, and the objects of the relationships its records observe besides, each from the
            // record its declaration was kept from: a series observation's own record, and for a
            // current-state unit the record each ranking kept. The last unit moves what is shared
            // rather than cloning it; earlier ones clone.
            let is_last = index + 1 == unit_count;
            let (joined, unit_scope) = if is_last {
                (mem::take(&mut relationships), scope.take())
            } else {
                (relationships.clone(), scope.clone())
            };
            let unit_relationships = Self::unit_relationships(joined, kept);

            // A store keeps no unit without a fragment; one would name no entity to write.
            if let Ok(fragments) = AssembledFragments::try_from_smallvec(fragments) {
                entities.push(AssembledEntity::new(base_id.clone(), unit_scope, expires_at, unit_relationships, fragments));
            }
        }

        Ok(IdAssembly {
            units: entities,
            merge,
            joined,
            discarded,
        })
    }
}

impl EntitySource for FragmentResolver {
    fn assemble(&self, base_id: &NgsiLdUri) -> Result<IdAssembly> {
        self.assemble_with(base_id, &self.mapping_registry.snapshot())
    }

    fn get_entity_ids(&self) -> Result<Vec<NgsiLdUri>> {
        Ok(self.entity_store.get_entity_ids()?)
    }

    fn get_unique_entity_count(&self) -> Result<u64> {
        Ok(u64::try_from(self.entity_store.count()).unwrap_or(u64::MAX))
    }

    fn get_emitted_count(&self) -> Result<u64> {
        Ok(u64::try_from(self.entity_store.unit_count()).unwrap_or(u64::MAX))
    }

    /// Assembly is parallel per chunk via rayon, then `emit` is called serially on the driving
    /// thread: emitting inside the rayon closure would deadlock, because rayon workers blocked on a
    /// full downstream channel saturate the global pool and starve the next stage's own `par_iter`.
    /// Collecting each chunk first keeps the workers pure-CPU and confines any back-pressure blocking
    /// to the driving thread. Each base id's units are emitted contiguously so the aggregator can
    /// group by id while holding one id at a time. Losses are recorded on the driving thread too, so
    /// the tallies need no lock.
    fn drive_assembly(
        &self,
        batch_size: usize,
        losses: &mut AssemblyLosses,
        emit: &mut dyn FnMut(Result<AssembledEntity>) -> ControlFlow<()>,
    ) -> Result<AssemblyTiming> {
        let id_chunk = self.id_chunk_size(batch_size);
        let mappings = self.mapping_registry.snapshot();
        let mut assembly = Duration::ZERO;
        let mut broken = false;

        self.entity_store.for_each_entity_id_chunk(id_chunk, &mut |chunk: Vec<NgsiLdUri>| {
            if broken {
                return Ok(());
            }
            let started = Instant::now();
            let assembled: Vec<Result<IdAssembly>> = chunk.par_iter().map(|urn| self.assemble_with(urn, &mappings)).collect();
            assembly = assembly.saturating_add(started.elapsed());

            'chunk: for (base_id, result) in chunk.iter().zip(assembled) {
                match result {
                    Ok(IdAssembly {
                        units,
                        merge,
                        joined,
                        discarded,
                    }) => {
                        if let Some(merge) = merge {
                            losses.merged.record(merge);
                        }
                        if let Some(joined) = joined {
                            losses.joined.record(joined);
                        }
                        for MappingDiscards {
                            mapping_id,
                            mapping,
                            discarded,
                        } in discarded
                        {
                            if let Some(records) = NonZeroU64::new(discarded.unresolvable()) {
                                losses.discarded.record(mapping_id, base_id, records, &self.observed_at_failures);
                            }
                            for unreadable in discarded.unreadable() {
                                losses.unreadable.record(mapping_id, &mapping, unreadable);
                            }
                        }
                        for entity in units {
                            if emit(Ok(entity)).is_break() {
                                broken = true;
                                break 'chunk;
                            }
                        }
                    }
                    Err(error) => {
                        if emit(Err(error)).is_break() {
                            broken = true;
                            break 'chunk;
                        }
                    }
                }
            }
            Ok(())
        })?;

        Ok(AssemblyTiming { assembly })
    }

    fn destroy(&self) {
        let _ = self.entity_store.destroy();
        let _ = self.relationship_store.destroy();
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        assembly_losses::AssemblyLosses,
        entity_source::EntitySource,
        entity_store::{
            dashmap_latest_store::DashMapLatestEntityStore,
            dashmap_series_store::DashMapSeriesEntityStore,
            observations::RecordRanking,
            redb_latest_store::RedbLatestEntityStore,
            redb_series_store::RedbSeriesEntityStore,
            store::{EntityStore, FragmentWrite, tests::READS_EVERYTHING},
        },
        error::ResolverError,
        field_path::FieldPath,
        fragment_resolver::FragmentResolver,
        fragment_sink::FragmentSink,
        mapping_id::MappingId,
        record_merge::RecordMerge,
        relationship_store::{
            dashmap_store::DashMapRelationshipStore,
            relationship_edge::{FragmentEdges, RelationshipEdge},
        },
        test_order::{EVERY_ORDER_OF_THREE, next_batch, next_position},
    };
    use cassiopeia_ir::{
        assembled_entity::AssembledEntity,
        fragment::Fragment,
        instance_index::InstanceIndex,
        mapped::Mapped,
        path_step::PathStep,
        relationship_key::RelationshipKey,
        relationship_key_error::RelationshipKeyError,
        relationship_object::RelationshipObject,
        relationship_path::RelationshipPath,
        relationships::InstanceObjects,
        source_position::SourcePosition,
    };
    use cassiopeia_mapping::{
        compiled::compiled_entity_template::CompiledEntityTemplate,
        source_reads::{SourceKey, SourceReads},
        template::{record_bindings::RecordBindings, runner::TemplateRunner},
        template_site::TemplateSite,
    };
    use cassiopeia_mapping_v4::read::compile;
    use cassiopeia_mapping_v5::read::compile as compile_v5;
    use cassiopeia_ngsi_ld::entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{num::NonZeroU64, ops::ControlFlow, path::Path, slice, sync::Arc, time::Duration};

    const TEMPORAL: &str = r#"{
        version: "v4",
        dataModel: "AirQualityObserved",
        identity: { entityName: "Station-{{ id }}" },
        attributes: {
            temperature: {
                source: "{{ temperature }}",
                properties: { observedAt: { source: "{{ timestamp }}" } },
            },
        },
    }"#;

    const SIMPLE: &str = r#"{
        version: "v4",
        dataModel: "AirQualityObserved",
        identity: { entityName: "Station-{{ id }}" },
        attributes: { temperature: { source: "{{ temperature }}" } },
    }"#;

    /// A static mapping that reads every key of its records.
    const READING_EVERYTHING: &str = r#"{
        version: "v4",
        dataModel: "AirQualityObserved",
        identity: { entityName: "Station-{{ id }}" },
        attributes: { record: { source: "{{ context }}" } },
    }"#;

    const OTHER: &str = r#"{
        version: "v4",
        dataModel: "AirQualityObserved",
        identity: { entityName: "Station-{{ id }}" },
        attributes: { name: { source: "{{ name }}" } },
    }"#;

    /// Builds a resolver over `store` holding `document`'s mapping.
    fn resolver_over(store: Box<dyn EntityStore>, document: &str) -> (FragmentResolver, Arc<CompiledEntityTemplate>) {
        let mut runner = TemplateRunner::new();
        let mapping = Arc::clone(&compile(document, Path::new("test.json5"), &mut runner).unwrap().0.entities()[0]);
        let resolver = runner.resolver();
        (FragmentResolver::new(store, Box::new(DashMapRelationshipStore::new()), resolver), mapping)
    }

    /// Stores `observations` observations of one id, then drives assembly recording the chunk each
    /// emitted unit arrived in.
    fn chunk_sizes(observations: usize, ids: usize, batch_size: usize) -> Vec<usize> {
        let (resolver, mapping) = resolver_over(Box::new(DashMapSeriesEntityStore::new()), TEMPORAL);
        let sink: &dyn FragmentSink = &resolver;
        for id in 0..ids {
            for observation in 0..observations {
                let urn: NgsiLdUri = format!("urn:ngsi-ld:Station:{id}").parse().unwrap();
                let record = json!({ "temperature": observation, "timestamp": format!("2026-04-03T22:{observation:02}:00Z") });
                sink.resolve(Mapped::new(
                    Fragment::builder().source_data(record).target_id(urn).position(next_position()).build(),
                    Arc::clone(&mapping),
                ))
                .unwrap();
            }
        }

        // Each id assembles atomically, so a chunk's emitted count is the number of ids it covered
        // times the units each carries; recording it shows how large a slice assembly materialised.
        let mut per_chunk: Vec<usize> = Vec::new();
        let mut seen = 0;
        let mut last_id: Option<NgsiLdUri> = None;
        resolver
            .drive_assembly(batch_size, &mut AssemblyLosses::new(), &mut |result| {
                let entity = result.unwrap();
                if last_id.as_ref() != Some(entity.id()) {
                    last_id = Some(entity.id().clone());
                    per_chunk.push(0);
                }
                if let Some(chunk) = per_chunk.last_mut() {
                    *chunk += 1;
                }
                seen += 1;
                ControlFlow::Continue(())
            })
            .unwrap();
        assert_eq!(seen, observations * ids);
        per_chunk
    }

    #[test]
    fn a_series_id_with_many_units_still_emits_every_observation() {
        let per_id = chunk_sizes(50, 4, 100);

        assert_eq!(per_id.len(), 4);
        assert!(per_id.iter().all(|count| *count == 50));
    }

    #[test]
    fn the_id_chunk_shrinks_so_a_chunk_yields_about_one_batch_of_units() {
        let (resolver, mapping) = resolver_over(Box::new(DashMapSeriesEntityStore::new()), TEMPORAL);
        let sink: &dyn FragmentSink = &resolver;
        for id in 0..10 {
            for observation in 0..100 {
                let urn: NgsiLdUri = format!("urn:ngsi-ld:Station:{id}").parse().unwrap();
                let record = json!({ "temperature": observation, "timestamp": format!("2026-04-03T22:{observation:02}:00Z") });
                sink.resolve(Mapped::new(
                    Fragment::builder().source_data(record).target_id(urn).position(next_position()).build(),
                    Arc::clone(&mapping),
                ))
                .unwrap();
            }
        }

        // 1000 units across 10 ids is 100 units per id, so a 200-unit batch covers two ids at a time
        // rather than the whole store.
        assert_eq!(resolver.id_chunk_size(200), 2);
    }

    #[test]
    fn one_unit_per_id_leaves_the_chunk_at_the_full_batch_size() {
        let (resolver, mapping) = resolver_over(Box::new(DashMapLatestEntityStore::new()), SIMPLE);
        let sink: &dyn FragmentSink = &resolver;
        for id in 0..5 {
            let urn: NgsiLdUri = format!("urn:ngsi-ld:Station:{id}").parse().unwrap();
            sink.resolve(Mapped::new(
                Fragment::builder()
                    .source_data(json!({ "temperature": 20 }))
                    .target_id(urn)
                    .position(next_position())
                    .build(),
                Arc::clone(&mapping),
            ))
            .unwrap();
        }

        assert_eq!(resolver.id_chunk_size(10_000), 10_000);
    }

    #[test]
    fn an_empty_store_yields_a_usable_chunk_size_and_assembles_nothing() {
        let (resolver, _mapping) = resolver_over(Box::new(DashMapSeriesEntityStore::new()), TEMPORAL);

        assert!(resolver.id_chunk_size(10_000) >= 1);
        let mut emitted = 0;
        resolver
            .drive_assembly(10_000, &mut AssemblyLosses::new(), &mut |_result| {
                emitted += 1;
                ControlFlow::Continue(())
            })
            .unwrap();
        assert_eq!(emitted, 0);
    }

    #[test]
    fn the_scan_reports_the_time_its_chunks_took() {
        let (resolver, mapping) = resolver_over(Box::new(DashMapSeriesEntityStore::new()), TEMPORAL);
        let sink: &dyn FragmentSink = &resolver;
        for observation in 0..20 {
            let urn: NgsiLdUri = "urn:ngsi-ld:Station:1".parse().unwrap();
            let record = json!({ "temperature": observation, "timestamp": format!("2026-04-03T22:{observation:02}:00Z") });
            sink.resolve(Mapped::new(
                Fragment::builder().source_data(record).target_id(urn).position(next_position()).build(),
                Arc::clone(&mapping),
            ))
            .unwrap();
        }

        let timing = resolver
            .drive_assembly(8, &mut AssemblyLosses::new(), &mut |_result| ControlFlow::Continue(()))
            .unwrap();

        assert!(timing.assembly > Duration::ZERO);
    }

    /// Loads every mapping into one runner so a single resolver serves them all.
    fn resolver_with(store: Box<dyn EntityStore>, documents: &[&str]) -> (FragmentResolver, Vec<Arc<CompiledEntityTemplate>>) {
        let mut runner = TemplateRunner::new();
        let mappings: Vec<Arc<CompiledEntityTemplate>> = documents
            .iter()
            .map(|document| Arc::clone(&compile(document, Path::new("test.json5"), &mut runner).unwrap().0.entities()[0]))
            .collect();
        let resolver = runner.resolver();
        let fragment_resolver = FragmentResolver::new(store, Box::new(DashMapRelationshipStore::new()), resolver);
        (fragment_resolver, mappings)
    }

    fn urn(value: &str) -> NgsiLdUri {
        value.parse().unwrap()
    }

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).unwrap()
    }

    /// The one assembled unit for a base id, asserting exactly one exists.
    fn only_unit(resolver: &FragmentResolver, id: &NgsiLdUri) -> AssembledEntity {
        let mut units = resolver.assemble(id).unwrap().units;
        assert_eq!(units.len(), 1, "expected exactly one unit for {id}");
        units.remove(0)
    }

    #[test]
    fn resolve_then_assemble_returns_the_stored_data() {
        let (resolver, mappings) = resolver_with(Box::new(DashMapLatestEntityStore::new()), &[SIMPLE]);
        let station = urn("urn:ngsi-ld:Station:1");
        let fragment = Fragment::builder()
            .source_data(json!({"temperature": 21.5}))
            .target_id(station.clone())
            .position(next_position())
            .build();

        resolver.resolve(Mapped::new(fragment, Arc::clone(&mappings[0]))).unwrap();

        let unit = only_unit(&resolver, &station);
        assert_eq!(unit.id().to_string(), "urn:ngsi-ld:Station:1");
        assert_eq!(unit.fragments().len(), 1);
        assert_eq!(**unit.fragments()[0].record(), json!({"temperature": 21.5}));
    }

    #[test]
    fn a_later_record_that_shortens_a_static_mapping_s_expiry_is_the_one_assembled() {
        let (resolver, mappings) = resolver_with(Box::new(DashMapLatestEntityStore::new()), &[SIMPLE]);
        let station = urn("urn:ngsi-ld:Station:1");
        let instant = |seconds: i64| Utc.timestamp_opt(seconds, 0).single().unwrap();
        let first = Fragment::builder()
            .source_data(json!({"temperature": 20}))
            .target_id(station.clone())
            .position(next_position())
            .expires_at(Some(instant(300)))
            .build();
        let second = Fragment::builder()
            .source_data(json!({"temperature": 21}))
            .target_id(station.clone())
            .position(next_position())
            .expires_at(Some(instant(100)))
            .build();

        resolver.resolve(Mapped::new(first, Arc::clone(&mappings[0]))).unwrap();
        resolver.resolve(Mapped::new(second, Arc::clone(&mappings[0]))).unwrap();

        assert_eq!(only_unit(&resolver, &station).expires_at(), &Some(instant(100)));
    }

    #[test]
    fn a_second_mapping_without_an_expiry_leaves_the_assembled_entity_without_one() {
        let (resolver, mappings) = resolver_with(Box::new(DashMapLatestEntityStore::new()), &[SIMPLE, OTHER]);
        let station = urn("urn:ngsi-ld:Station:1");
        let instant = Utc.timestamp_opt(300, 0).single().unwrap();
        let expiring = Fragment::builder()
            .source_data(json!({"temperature": 20}))
            .target_id(station.clone())
            .position(next_position())
            .expires_at(Some(instant))
            .build();
        let unexpiring = Fragment::builder()
            .source_data(json!({"name": "North"}))
            .target_id(station.clone())
            .position(next_position())
            .build();

        resolver.resolve(Mapped::new(expiring, Arc::clone(&mappings[0]))).unwrap();
        resolver.resolve(Mapped::new(unexpiring, Arc::clone(&mappings[1]))).unwrap();

        assert_eq!(only_unit(&resolver, &station).expires_at(), &None);
    }

    #[test]
    fn a_child_context_becomes_a_relationship_on_the_source_entity() {
        let (resolver, mappings) = resolver_with(Box::new(DashMapLatestEntityStore::new()), &[SIMPLE]);
        let station = urn("urn:ngsi-ld:Station:1");
        let road = urn("urn:ngsi-ld:Road:9");
        let context = RelationshipObject::new(RelationshipKey::Path(RelationshipPath::flat(name("refRoad"))), road.clone());
        let fragment = Fragment::builder()
            .source_data(json!({"t": 1}))
            .target_id(station.clone())
            .position(next_position())
            .objects(vec![context])
            .build();

        resolver.resolve(Mapped::new(fragment, Arc::clone(&mappings[0]))).unwrap();

        let unit = only_unit(&resolver, &station);
        assert_eq!(unit.relationships().top_level().get(&name("refRoad")).map(Vec::as_slice), Some(&[road][..]));
        assert_eq!(unit.relationships().nested(), &None);
        assert_eq!(unit.relationships().instances(), &None);
    }

    #[test]
    fn records_merged_into_one_entity_link_each_target_once_in_first_seen_order() {
        let (resolver, mappings) = resolver_with(Box::new(DashMapLatestEntityStore::new()), &[SIMPLE]);
        let ref_line = || RelationshipKey::Path(RelationshipPath::flat(name("refLine")));
        let lines = |targets: &[&str]| {
            targets
                .iter()
                .map(|target| RelationshipObject::new(ref_line(), urn(target)))
                .collect::<Vec<RelationshipObject>>()
        };
        let victoria = urn("urn:ngsi-ld:TransportStation:VIC");
        let bank = urn("urn:ngsi-ld:TransportStation:BAN");
        let shared = [
            "urn:ngsi-ld:GtfsRoute:circle",
            "urn:ngsi-ld:GtfsRoute:district",
            "urn:ngsi-ld:GtfsRoute:victoria",
        ];
        let records = [
            (&victoria, lines(&shared)),
            (&victoria, lines(&shared)),
            (&victoria, lines(&shared)),
            (&bank, lines(&["urn:ngsi-ld:GtfsRoute:central"])),
            (&bank, lines(&["urn:ngsi-ld:GtfsRoute:northern"])),
        ];

        for (station, contexts) in records {
            let fragment = Fragment::builder()
                .source_data(json!({"t": 1}))
                .target_id(station.clone())
                .position(next_position())
                .objects(contexts)
                .build();
            resolver.resolve(Mapped::new(fragment, Arc::clone(&mappings[0]))).unwrap();
        }

        assert_eq!(
            only_unit(&resolver, &victoria).relationships().top_level().get(&name("refLine")),
            Some(&shared.map(urn).to_vec())
        );
        assert_eq!(
            only_unit(&resolver, &bank).relationships().top_level().get(&name("refLine")),
            Some(&vec![urn("urn:ngsi-ld:GtfsRoute:central"), urn("urn:ngsi-ld:GtfsRoute:northern")])
        );
    }

    #[test]
    fn a_nested_child_context_becomes_a_nested_relationship() {
        let (resolver, mappings) = resolver_with(Box::new(DashMapLatestEntityStore::new()), &[SIMPLE]);
        let movie = urn("urn:ngsi-ld:Movie:1");
        let character = urn("urn:ngsi-ld:Character:JackSparrow");
        let path = RelationshipPath::flat(name("hasLeadActor")).push_step(PathStep::new(name("playsCharacter")));
        let context = RelationshipObject::new(RelationshipKey::Path(path.clone()), character.clone());
        let fragment = Fragment::builder()
            .source_data(json!({"t": 1}))
            .target_id(movie.clone())
            .position(next_position())
            .objects(vec![context])
            .build();

        resolver.resolve(Mapped::new(fragment, Arc::clone(&mappings[0]))).unwrap();

        let unit = only_unit(&resolver, &movie);
        assert!(unit.relationships().top_level().is_empty());
        assert_eq!(
            unit.relationships().nested().as_ref().and_then(|map| map.get(&path)).map(Vec::as_slice),
            Some(&[character][..])
        );
    }

    #[test]
    fn instance_child_contexts_become_per_instance_objects_keyed_by_their_index() {
        let (resolver, mappings) = resolver_with(Box::new(DashMapLatestEntityStore::new()), &[SIMPLE]);
        let route = urn("urn:ngsi-ld:Route:1");
        let instance = |index: usize| RelationshipKey::Instance {
            attribute: name("servesAirports"),
            index: InstanceIndex::from(index),
        };
        // The first instance minted nothing, so only the second and third carry objects.
        let contexts = vec![
            RelationshipObject::new(instance(1), urn("urn:ngsi-ld:Airport:2")),
            RelationshipObject::new(instance(2), urn("urn:ngsi-ld:Airport:3")),
            RelationshipObject::new(instance(2), urn("urn:ngsi-ld:Airport:4")),
        ];
        let fragment = Fragment::builder()
            .source_data(json!({"t": 1}))
            .target_id(route.clone())
            .position(next_position())
            .objects(contexts)
            .build();

        resolver.resolve(Mapped::new(fragment, Arc::clone(&mappings[0]))).unwrap();

        let unit = only_unit(&resolver, &route);
        assert!(unit.relationships().top_level().is_empty());
        let per_instance = unit
            .relationships()
            .instances()
            .as_ref()
            .and_then(|map| map.get(&name("servesAirports")))
            .unwrap();
        assert_eq!(
            per_instance,
            &InstanceObjects::from([
                (InstanceIndex::from(1), vec![urn("urn:ngsi-ld:Airport:2")]),
                (InstanceIndex::from(2), vec![urn("urn:ngsi-ld:Airport:3"), urn("urn:ngsi-ld:Airport:4")]),
            ])
        );
    }

    #[test]
    fn a_corrupt_stored_relationship_key_fails_assembly() {
        let (resolver, mappings) = resolver_with(Box::new(DashMapLatestEntityStore::new()), &[SIMPLE]);
        let station = urn("urn:ngsi-ld:Station:1");
        resolver
            .resolve(Mapped::new(
                Fragment::builder()
                    .source_data(json!({"t": 1}))
                    .target_id(station.clone())
                    .position(next_position())
                    .build(),
                Arc::clone(&mappings[0]),
            ))
            .unwrap();
        let corrupt = [RelationshipEdge {
            parent: station.clone(),
            property: "servesAirports#first".to_owned(),
            child: urn("urn:ngsi-ld:Airport:1"),
        }];
        resolver
            .relationship_store
            .add_edges(FragmentEdges {
                position: next_position(),
                edges: &corrupt,
            })
            .unwrap();

        let error = resolver.assemble(&station).unwrap_err();

        assert!(matches!(error, ResolverError::RelationshipKey(RelationshipKeyError::InstanceIndex { .. })));
    }

    #[test]
    fn two_mappings_targeting_one_id_join_into_one_unit_carrying_both() {
        let (resolver, mappings) = resolver_with(Box::new(DashMapLatestEntityStore::new()), &[SIMPLE, OTHER]);
        let station = urn("urn:ngsi-ld:Station:1");

        resolver
            .resolve(Mapped::new(
                Fragment::builder()
                    .source_data(json!({"temperature": 1}))
                    .target_id(station.clone())
                    .position(next_position())
                    .build(),
                Arc::clone(&mappings[0]),
            ))
            .unwrap();
        resolver
            .resolve(Mapped::new(
                Fragment::builder()
                    .source_data(json!({"name": "s"}))
                    .target_id(station.clone())
                    .position(next_position())
                    .build(),
                Arc::clone(&mappings[1]),
            ))
            .unwrap();

        let unit = only_unit(&resolver, &station);
        assert_eq!(unit.fragments().len(), 2);
        let datas: Vec<&serde_json::Value> = unit.fragments().iter().map(|fragment| &**fragment.record()).collect();
        assert!(datas.contains(&&json!({"temperature": 1})));
        assert!(datas.contains(&&json!({"name": "s"})));
    }

    #[test]
    fn temporal_records_for_one_id_keep_the_latest_in_current_state() {
        let (resolver, mappings) = resolver_with(Box::new(DashMapLatestEntityStore::new()), &[TEMPORAL]);
        let base = urn("urn:ngsi-ld:Station:1");

        for (temperature, timestamp) in [(20, "2026-04-03T22:00:20Z"), (21, "2026-04-03T22:05:20Z")] {
            resolver
                .resolve(Mapped::new(
                    Fragment::builder()
                        .source_data(json!({"temperature": temperature, "timestamp": timestamp}))
                        .target_id(base.clone())
                        .position(next_position())
                        .build(),
                    Arc::clone(&mappings[0]),
                ))
                .unwrap();
        }

        assert_eq!(resolver.get_entity_ids().unwrap(), vec![base.clone()]);
        let unit = only_unit(&resolver, &base);
        assert_eq!(**unit.fragments()[0].record(), json!({"temperature": 21, "timestamp": "2026-04-03T22:05:20Z"}));
    }

    #[test]
    fn a_series_store_emits_one_id_contiguous_unit_per_observation() {
        let (resolver, mappings) = resolver_with(Box::new(DashMapSeriesEntityStore::new()), &[TEMPORAL]);
        let base = urn("urn:ngsi-ld:Station:1");

        for (temperature, timestamp) in [(20, "2026-04-03T22:00:20Z"), (21, "2026-04-03T22:05:20Z"), (22, "2026-04-03T22:10:20Z")] {
            resolver
                .resolve(Mapped::new(
                    Fragment::builder()
                        .source_data(json!({"temperature": temperature, "timestamp": timestamp}))
                        .target_id(base.clone())
                        .position(next_position())
                        .build(),
                    Arc::clone(&mappings[0]),
                ))
                .unwrap();
        }

        assert_eq!(resolver.get_emitted_count().unwrap(), 3);
        assert_eq!(resolver.get_unique_entity_count().unwrap(), 1);
        let units = resolver.assemble(&base).unwrap().units;
        assert_eq!(units.len(), 3);
        for unit in &units {
            assert_eq!(unit.id(), &base);
            assert_eq!(unit.fragments().len(), 1);
        }
    }

    #[test]
    fn a_series_batch_written_from_many_threads_hands_each_id_on_in_source_order_in_every_series_store() {
        let series_stores: [Box<dyn EntityStore>; 2] = [Box::new(DashMapSeriesEntityStore::new()), Box::new(RedbSeriesEntityStore::new().unwrap())];
        for store in series_stores {
            let (resolver, mappings) = resolver_with(store, &[TEMPORAL]);
            // The station first in the source sorts last by its text, so only the source order puts it
            // first.
            let stations = [urn("urn:ngsi-ld:Station:B"), urn("urn:ngsi-ld:Station:A")];
            let first = SourcePosition::first_of(0);
            let batch = (0..400_usize)
                .map(|record| {
                    Mapped::new(
                        Fragment::builder()
                            .source_data(json!({"temperature": record, "timestamp": "2026-04-03T22:00:00Z"}))
                            .target_id(stations[record % 2].clone())
                            .position(first.advanced(record))
                            .build(),
                        Arc::clone(&mappings[0]),
                    )
                })
                .collect();

            assert!(resolver.resolve_batch(batch).iter().all(Result::is_ok));

            assert_eq!(resolver.get_entity_ids().unwrap(), stations);
            for (offset, station) in stations.iter().enumerate() {
                let temperatures: Vec<serde_json::Value> = resolver
                    .assemble(station)
                    .unwrap()
                    .units
                    .iter()
                    .map(|unit| unit.fragments()[0].record()["temperature"].clone())
                    .collect();
                let expected: Vec<serde_json::Value> = (offset..400).step_by(2).map(|record| json!(record)).collect();
                assert_eq!(temperatures, expected, "{station}");
            }
        }
    }

    #[test]
    fn ids_written_from_many_threads_are_handed_on_in_the_order_of_their_first_records_in_every_current_state_store() {
        /// One record of the input at `input` for each of `records`, the record at `record` naming the
        /// station `record` steps through `stations` to.
        fn batch(stations: &[NgsiLdUri], mapping: &Arc<CompiledEntityTemplate>, input: u32, records: impl Iterator<Item = usize>) -> Vec<Mapped<Fragment>> {
            records
                .map(|record| {
                    Mapped::new(
                        Fragment::builder()
                            .source_data(json!({"temperature": record}))
                            .target_id(stations[record % stations.len()].clone())
                            .position(SourcePosition::first_of(input).advanced(record))
                            .build(),
                        Arc::clone(mapping),
                    )
                })
                .collect()
        }

        let current_state_stores: [Box<dyn EntityStore>; 2] = [Box::new(DashMapLatestEntityStore::new()), Box::new(RedbLatestEntityStore::new().unwrap())];
        for store in current_state_stores {
            let (resolver, mappings) = resolver_with(store, &[SIMPLE]);
            // The stations' text runs opposite to the order of their first records, so only that order
            // puts them in this one.
            let stations: Vec<NgsiLdUri> = (0..60_usize).rev().map(|station| urn(&format!("urn:ngsi-ld:Station:{station:02}"))).collect();

            // The second input's records reach the store first, four for each station, and the first
            // input's two for every other station after them.
            assert!(resolver.resolve_batch(batch(&stations, &mappings[0], 1, 0..240)).iter().all(Result::is_ok));
            assert!(
                resolver
                    .resolve_batch(batch(&stations, &mappings[0], 0, (1..120).step_by(2)))
                    .iter()
                    .all(Result::is_ok)
            );

            let expected: Vec<NgsiLdUri> = stations.iter().skip(1).step_by(2).chain(stations.iter().step_by(2)).cloned().collect();
            assert_eq!(resolver.get_entity_ids().unwrap(), expected);
        }
    }

    /// A station observed at a site, by a device measuring its temperature, both at the time of each
    /// record, and served by lines it does not observe.
    const LINKED: &str = r#"{
        version: "v4",
        dataModel: "AirQualityObserved",
        identity: { entityName: "Station-{{ id }}" },
        attributes: {
            temperature: {
                source: "{{ temperature }}",
                properties: {
                    observedAt: { source: "{{ timestamp }}" },
                    measuredBy: { type: "Relationship", target: { entity: "Device" }, source: "{{ device }}" },
                },
            },
            hasSite: {
                type: "Relationship",
                target: { entity: "Site" },
                source: "{{ site }}",
                properties: { observedAt: { source: "{{ timestamp }}" } },
            },
            servedBy: { type: "ListRelationship", target: { entity: "Line" }, source: "{{ lines }}" },
        },
    }"#;

    #[test]
    fn a_series_observation_takes_its_own_record_s_objects_of_an_observed_relationship_and_the_joined_ones_of_any_other_in_every_series_store() {
        let series_stores: [Box<dyn EntityStore>; 2] = [Box::new(DashMapSeriesEntityStore::new()), Box::new(RedbSeriesEntityStore::new().unwrap())];
        let flat = |attribute: &str, target: &str| RelationshipObject::new(RelationshipKey::Path(RelationshipPath::flat(name(attribute))), urn(target));
        let sensor = RelationshipPath::flat(name("temperature")).push_step(PathStep::new(name("measuredBy")));
        for store in series_stores {
            let (resolver, mappings) = resolver_with(store, &[LINKED]);
            let base = urn("urn:ngsi-ld:Station:1");
            // The third record names the first one's site again, which a series keeps on the third
            // observation as on the first.
            let records = [
                (
                    vec![
                        flat("hasSite", "urn:ngsi-ld:Site:A"),
                        RelationshipObject::new(RelationshipKey::Path(sensor.clone()), urn("urn:ngsi-ld:Device:D1")),
                        flat("servedBy", "urn:ngsi-ld:Line:U2"),
                    ],
                    "2026-04-03T22:00:20Z",
                ),
                (
                    vec![flat("hasSite", "urn:ngsi-ld:Site:B"), flat("servedBy", "urn:ngsi-ld:Line:U1")],
                    "2026-04-03T22:05:20Z",
                ),
                (
                    vec![flat("hasSite", "urn:ngsi-ld:Site:A"), flat("servedBy", "urn:ngsi-ld:Line:U2")],
                    "2026-04-03T22:10:20Z",
                ),
            ];
            let first = SourcePosition::first_of(0);
            let batch = records
                .into_iter()
                .enumerate()
                .map(|(record, (objects, timestamp))| {
                    Mapped::new(
                        Fragment::builder()
                            .source_data(json!({"temperature": record, "timestamp": timestamp}))
                            .target_id(base.clone())
                            .position(first.advanced(record))
                            .objects(objects)
                            .build(),
                        Arc::clone(&mappings[0]),
                    )
                })
                .collect();

            assert!(resolver.resolve_batch(batch).iter().all(Result::is_ok));

            let units = resolver.assemble(&base).unwrap().units;
            let sites: Vec<Option<&Vec<NgsiLdUri>>> = units.iter().map(|unit| unit.relationships().top_level().get(&name("hasSite"))).collect();
            assert_eq!(
                sites,
                [
                    Some(&vec![urn("urn:ngsi-ld:Site:A")]),
                    Some(&vec![urn("urn:ngsi-ld:Site:B")]),
                    Some(&vec![urn("urn:ngsi-ld:Site:A")]),
                ]
            );
            let sensors: Vec<Option<&Vec<NgsiLdUri>>> = units
                .iter()
                .map(|unit| unit.relationships().nested().as_ref().and_then(|nested| nested.get(&sensor)))
                .collect();
            assert_eq!(sensors, [Some(&vec![urn("urn:ngsi-ld:Device:D1")]), None, None]);
            // The lines are not observed, so every observation holds the lines of every record, each
            // once at its first place, as current-state output does.
            let lines = vec![urn("urn:ngsi-ld:Line:U2"), urn("urn:ngsi-ld:Line:U1")];
            let served: Vec<Option<&Vec<NgsiLdUri>>> = units.iter().map(|unit| unit.relationships().top_level().get(&name("servedBy"))).collect();
            assert_eq!(served, [Some(&lines), Some(&lines), Some(&lines)]);
        }
    }

    /// A station whose temperature, with the device that measured it, and whose site are each
    /// observed at a time of their own, beside the lines serving it, which no record observes.
    const LINKED_IN_TWO_SLOTS: &str = r#"{
        version: "v4",
        dataModel: "AirQualityObserved",
        identity: { entityName: "Station-{{ id }}" },
        attributes: {
            temperature: {
                source: "{{ temperature }}",
                properties: {
                    observedAt: { source: "{{ t_at }}" },
                    measuredBy: { type: "Relationship", target: { entity: "Device" }, source: "{{ device }}" },
                },
            },
            hasSite: {
                type: "Relationship",
                target: { entity: "Site" },
                source: "{{ site }}",
                properties: { observedAt: { source: "{{ site_at }}" } },
            },
            servedBy: { type: "ListRelationship", target: { entity: "Line" }, source: "{{ lines }}" },
        },
    }"#;

    #[test]
    fn a_current_state_entity_takes_each_observed_relationship_s_objects_from_the_record_its_attribute_was_kept_from_and_joins_the_others_in_every_store_and_order()
     {
        let flat = |attribute: &str, target: &str| RelationshipObject::new(RelationshipKey::Path(RelationshipPath::flat(name(attribute))), urn(target));
        let sensor = RelationshipPath::flat(name("temperature")).push_step(PathStep::new(name("measuredBy")));
        let measured = |target: &str| RelationshipObject::new(RelationshipKey::Path(sensor.clone()), urn(target));
        // The first record holds the latest temperature, the second the latest site and is the
        // newest over all, and the third is older in both, so it is released.
        let records = [
            (
                vec![
                    flat("hasSite", "urn:ngsi-ld:Site:A"),
                    measured("urn:ngsi-ld:Device:D1"),
                    flat("servedBy", "urn:ngsi-ld:Line:U2"),
                ],
                "2026-04-03T11:00:00Z",
                "2026-04-03T09:00:00Z",
            ),
            (
                vec![
                    flat("hasSite", "urn:ngsi-ld:Site:B"),
                    measured("urn:ngsi-ld:Device:D2"),
                    flat("servedBy", "urn:ngsi-ld:Line:U1"),
                ],
                "2026-04-03T10:00:00Z",
                "2026-04-03T12:00:00Z",
            ),
            (
                vec![
                    flat("hasSite", "urn:ngsi-ld:Site:C"),
                    measured("urn:ngsi-ld:Device:D3"),
                    flat("servedBy", "urn:ngsi-ld:Line:U2"),
                ],
                "2026-04-03T08:00:00Z",
                "2026-04-03T08:00:00Z",
            ),
        ];
        for reversed in [false, true] {
            let latest_stores: [Box<dyn EntityStore>; 2] = [Box::new(DashMapLatestEntityStore::new()), Box::new(RedbLatestEntityStore::new().unwrap())];
            for store in latest_stores {
                let (resolver, mappings) = resolver_with(store, &[LINKED_IN_TWO_SLOTS]);
                let base = urn("urn:ngsi-ld:Station:1");
                let first = SourcePosition::first_of(0);
                let mut batch: Vec<Mapped<Fragment>> = records
                    .iter()
                    .enumerate()
                    .map(|(record, (objects, t_at, site_at))| {
                        Mapped::new(
                            Fragment::builder()
                                .source_data(json!({"temperature": record, "t_at": t_at, "site_at": site_at}))
                                .target_id(base.clone())
                                .position(first.advanced(record))
                                // Every run hands the store its own copy of the record's objects.
                                .objects(objects.clone())
                                .build(),
                            Arc::clone(&mappings[0]),
                        )
                    })
                    .collect();
                if reversed {
                    batch.reverse();
                }

                assert!(resolver.resolve_batch(batch).iter().all(Result::is_ok));

                let units = resolver.assemble(&base).unwrap().units;
                let relationships = units[0].relationships();
                assert_eq!(
                    relationships.top_level().get(&name("hasSite")),
                    Some(&vec![urn("urn:ngsi-ld:Site:B")]),
                    "{reversed}"
                );
                assert_eq!(
                    relationships.nested().as_ref().and_then(|nested| nested.get(&sensor)),
                    Some(&vec![urn("urn:ngsi-ld:Device:D1")]),
                    "{reversed}"
                );
                assert_eq!(
                    relationships.top_level().get(&name("servedBy")),
                    Some(&vec![urn("urn:ngsi-ld:Line:U2"), urn("urn:ngsi-ld:Line:U1")]),
                    "{reversed}"
                );
            }
        }
    }

    /// A forecast whose relationship is observed, under the dataset each record names.
    const DATASET_LINKED: &str = r#"{
        version: "v5",
        entities: {
            forecast: {
                id: "urn:ngsi-ld:Forecast:{{ id }}",
                type: "Forecast",
                measuredBy: {
                    type: "Relationship",
                    object: "urn:ngsi-ld:Device:{{ device }}",
                    datasetId: "urn:ngsi-ld:Dataset:{{ model }}",
                    observedAt: "{{ time }}",
                },
            },
        },
    }"#;

    /// Three records of one forecast, each with the object it minted under the dataset it names: two
    /// of `ecmwf`, at `10:00` and `11:00`, and one of `gfs`, at `12:00`.
    fn dataset_linked_batch(mapping: &Arc<CompiledEntityTemplate>, base: &NgsiLdUri, order: [usize; 3]) -> Vec<Mapped<Fragment>> {
        let records = [
            ("ecmwf", "D1", "2026-03-01T10:00:00Z"),
            ("ecmwf", "D3", "2026-03-01T11:00:00Z"),
            ("gfs", "D2", "2026-03-01T12:00:00Z"),
        ];
        let first = SourcePosition::first_of(0);
        order
            .into_iter()
            .map(|record| {
                let (model, device, time) = records[record];
                let key: RelationshipPath = format!("measuredBy{{urn:ngsi-ld:Dataset:{model}}}").parse().unwrap();
                Mapped::new(
                    Fragment::builder()
                        .source_data(json!({"id": 1, "model": model, "device": device, "time": time}))
                        .target_id(base.clone())
                        .position(first.advanced(record))
                        .objects(vec![RelationshipObject::new(
                            RelationshipKey::Path(key),
                            urn(&format!("urn:ngsi-ld:Device:{device}")),
                        )])
                        .build(),
                    Arc::clone(mapping),
                )
            })
            .collect()
    }

    /// The objects the units of `resolver` hold for `base` under the instance of `measuredBy` each of
    /// the datasets of `models` names, unit by unit, one entry for each of `models`.
    fn dataset_objects(resolver: &FragmentResolver, base: &NgsiLdUri, models: &[&str]) -> Vec<Vec<Option<Vec<NgsiLdUri>>>> {
        let keys: Vec<RelationshipPath> = models
            .iter()
            .map(|model| format!("measuredBy{{urn:ngsi-ld:Dataset:{model}}}").parse().unwrap())
            .collect();
        resolver
            .assemble(base)
            .unwrap()
            .units
            .iter()
            .map(|unit| {
                keys.iter()
                    .map(|key| unit.relationships().nested().as_ref().and_then(|nested| nested.get(key)).cloned())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_current_state_entity_takes_each_dataset_s_relationship_objects_from_the_record_its_instance_was_kept_from_in_every_store_and_order() {
        for order in EVERY_ORDER_OF_THREE {
            let current_state_stores: [Box<dyn EntityStore>; 2] = [Box::new(DashMapLatestEntityStore::new()), Box::new(RedbLatestEntityStore::new().unwrap())];
            for store in current_state_stores {
                let mut runner = TemplateRunner::new();
                let mapping = Arc::clone(&compile_v5(DATASET_LINKED, Path::new("test.json5"), &mut runner).unwrap().0.entities()[0]);
                let resolver = FragmentResolver::new(store, Box::new(DashMapRelationshipStore::new()), runner.resolver());
                let base = urn("urn:ngsi-ld:Forecast:1");

                assert!(resolver.resolve_batch(dataset_linked_batch(&mapping, &base, order)).iter().all(Result::is_ok));

                // The earlier `ecmwf` record is released, and takes its object with it.
                assert_eq!(
                    dataset_objects(&resolver, &base, &["ecmwf", "gfs"]),
                    [vec![Some(vec![urn("urn:ngsi-ld:Device:D3")]), Some(vec![urn("urn:ngsi-ld:Device:D2")])]],
                    "{order:?}"
                );
            }
        }
    }

    #[test]
    fn a_series_observation_takes_the_relationship_objects_its_own_record_minted_under_its_dataset_in_every_series_store() {
        let series_stores: [Box<dyn EntityStore>; 2] = [Box::new(DashMapSeriesEntityStore::new()), Box::new(RedbSeriesEntityStore::new().unwrap())];
        for store in series_stores {
            let mut runner = TemplateRunner::new();
            let mapping = Arc::clone(&compile_v5(DATASET_LINKED, Path::new("test.json5"), &mut runner).unwrap().0.entities()[0]);
            let resolver = FragmentResolver::new(store, Box::new(DashMapRelationshipStore::new()), runner.resolver());
            let base = urn("urn:ngsi-ld:Forecast:1");

            assert!(
                resolver
                    .resolve_batch(dataset_linked_batch(&mapping, &base, [0, 1, 2]))
                    .iter()
                    .all(Result::is_ok)
            );

            assert_eq!(
                dataset_objects(&resolver, &base, &["ecmwf", "gfs"]),
                [
                    vec![Some(vec![urn("urn:ngsi-ld:Device:D1")]), None],
                    vec![Some(vec![urn("urn:ngsi-ld:Device:D3")]), None],
                    vec![None, Some(vec![urn("urn:ngsi-ld:Device:D2")])],
                ]
            );
        }
    }

    #[test]
    fn every_observation_of_a_series_id_resolves_to_the_one_registered_mapping() {
        let (resolver, mappings) = resolver_with(Box::new(DashMapSeriesEntityStore::new()), &[TEMPORAL]);
        let base = urn("urn:ngsi-ld:Station:1");
        for (temperature, timestamp) in [(20, "2026-04-03T22:00:20Z"), (21, "2026-04-03T22:05:20Z"), (22, "2026-04-03T22:10:20Z")] {
            resolver
                .resolve(Mapped::new(
                    Fragment::builder()
                        .source_data(json!({"temperature": temperature, "timestamp": timestamp}))
                        .target_id(base.clone())
                        .position(next_position())
                        .build(),
                    Arc::clone(&mappings[0]),
                ))
                .unwrap();
        }

        let units = resolver.assemble(&base).unwrap().units;

        assert_eq!(units.len(), 3);
        // Resolving the mapping once per distinct id must still hand every unit the very same
        // configuration the registry holds, not a copy of it.
        for unit in &units {
            assert_eq!(unit.fragments().len(), 1);
            assert!(Arc::ptr_eq(unit.fragments()[0].template(), &mappings[0]));
        }
    }

    #[test]
    fn a_joined_unit_gives_each_fragment_the_mapping_that_produced_it() {
        let (resolver, mappings) = resolver_with(Box::new(DashMapLatestEntityStore::new()), &[SIMPLE, OTHER]);
        let station = urn("urn:ngsi-ld:Station:1");
        resolver
            .resolve(Mapped::new(
                Fragment::builder()
                    .source_data(json!({"temperature": 1}))
                    .target_id(station.clone())
                    .position(next_position())
                    .build(),
                Arc::clone(&mappings[0]),
            ))
            .unwrap();
        resolver
            .resolve(Mapped::new(
                Fragment::builder()
                    .source_data(json!({"name": "s"}))
                    .target_id(station.clone())
                    .position(next_position())
                    .build(),
                Arc::clone(&mappings[1]),
            ))
            .unwrap();

        let unit = only_unit(&resolver, &station);

        assert_eq!(unit.fragments().len(), 2);
        for fragment in unit.fragments() {
            let expected = if **fragment.record() == json!({"temperature": 1}) {
                &mappings[0]
            } else {
                &mappings[1]
            };
            assert!(Arc::ptr_eq(fragment.template(), expected));
        }
    }

    #[test]
    fn a_fragment_carrying_an_unknown_mapping_id_reports_the_entity_as_unconfigured() {
        let (resolver, _mappings) = resolver_with(Box::new(DashMapSeriesEntityStore::new()), &[SIMPLE]);
        let station = urn("urn:ngsi-ld:Station:1");
        // Written straight to the store, so the id never passed through the registry.
        resolver
            .entity_store
            .store_fragment(FragmentWrite {
                base_id: station.clone(),
                source_data: json!({"temperature": 1}).into(),
                bindings: RecordBindings::none(),
                position: next_position(),
                batch: next_batch(),
                mapping_id: MappingId::new(9999),
                ranking: RecordRanking::Unranked,
                scope: None,
                expires_at: None,
                reads: &READS_EVERYTHING,
                objects: Vec::new(),
            })
            .unwrap();

        let error = resolver.assemble(&station).unwrap_err();

        assert!(matches!(error, ResolverError::MissingConfigForEntity { entity } if entity == station));
    }

    #[test]
    fn an_id_the_store_holds_nothing_for_reports_the_entity_as_unconfigured() {
        let (resolver, _mappings) = resolver_with(Box::new(DashMapSeriesEntityStore::new()), &[SIMPLE]);
        let station = urn("urn:ngsi-ld:Station:1");

        let error = resolver.assemble(&station).unwrap_err();

        assert!(matches!(error, ResolverError::MissingConfigForEntity { entity } if entity == station));
    }

    /// Every entity store a run can select, current-state and series, in memory and on disk.
    fn every_store() -> [Box<dyn EntityStore>; 4] {
        [
            Box::new(DashMapLatestEntityStore::new()),
            Box::new(RedbLatestEntityStore::new().unwrap()),
            Box::new(DashMapSeriesEntityStore::new()),
            Box::new(RedbSeriesEntityStore::new().unwrap()),
        ]
    }

    /// Resolves each `(mapping, id, record)` as its own batch, the way separate resolver batches land.
    fn resolve_each(resolver: &FragmentResolver, fragments: &[(&Arc<CompiledEntityTemplate>, &NgsiLdUri, serde_json::Value)]) {
        for (mapping, id, record) in fragments {
            let batch = vec![Mapped::new(
                Fragment::builder()
                    .source_data(record.clone())
                    .target_id((*id).clone())
                    .position(next_position())
                    .build(),
                Arc::clone(mapping),
            )];
            assert!(resolver.resolve_batch(batch).iter().all(Result::is_ok));
        }
    }

    /// The merge assembling one station reveals after `records` of one static mapping reading the
    /// whole record land on it, in `store`, each record resolved as its own batch.
    fn merge_of(store: Box<dyn EntityStore>, records: &[serde_json::Value]) -> Option<RecordMerge> {
        let (resolver, mappings) = resolver_with(store, &[READING_EVERYTHING]);
        assert_eq!(mappings[0].source_reads(), &SourceReads::Everything);
        let station = urn("urn:ngsi-ld:AirQualityObserved:Station");
        let fragments: Vec<(&Arc<CompiledEntityTemplate>, &NgsiLdUri, serde_json::Value)> =
            records.iter().map(|record| (&mappings[0], &station, record.clone())).collect();
        resolve_each(&resolver, &fragments);
        resolver.assemble(&station).unwrap().merge
    }

    fn records(count: u64) -> NonZeroU64 {
        NonZeroU64::new(count).unwrap()
    }

    #[test]
    fn two_disagreeing_records_of_one_mapping_assemble_with_a_merge_naming_the_field_in_every_store() {
        for store in every_store() {
            let debug = format!("{store:?}");

            let merge = merge_of(store, &[json!({"temperature": 20}), json!({"temperature": 21})]);

            assert_eq!(
                merge,
                Some(RecordMerge {
                    id: urn("urn:ngsi-ld:AirQualityObserved:Station"),
                    entity_type: name("AirQualityObserved").into(),
                    records: records(2),
                    field: FieldPath::new(&["temperature"]),
                }),
                "{debug}"
            );
        }
    }

    #[test]
    fn identical_records_of_one_mapping_assemble_without_a_merge_in_every_store() {
        for store in every_store() {
            let debug = format!("{store:?}");

            let merge = merge_of(store, &[json!({"temperature": 20, "tags": [1, 2]}), json!({"temperature": 20, "tags": [1, 2]})]);

            assert_eq!(merge, None, "{debug}");
        }
    }

    #[test]
    fn records_that_only_add_fields_to_one_another_assemble_without_a_merge_in_every_store() {
        for store in every_store() {
            let debug = format!("{store:?}");

            let merge = merge_of(
                store,
                &[
                    json!({"cell": "srbw", "temperature": 280.1}),
                    json!({"cell": "srbw", "wind_u": 3.2, "wind_v": -1.0}),
                    json!({"cell": "srbw", "gust": 7.5}),
                ],
            );

            assert_eq!(merge, None, "{debug}");
        }
    }

    #[test]
    fn a_disagreeing_leaf_beneath_nested_objects_is_named_by_its_path_in_every_store() {
        for store in every_store() {
            let debug = format!("{store:?}");

            let merge = merge_of(
                store,
                &[
                    json!({"shop": {"name": "BikeRent", "geometry": {"type": "Point", "coordinates": [-73.98, 40.78]}}}),
                    json!({"shop": {"name": "BikeRent", "geometry": {"type": "Point", "coordinates": [-74.00, 40.71]}}}),
                ],
            );

            assert_eq!(
                merge.map(|merge| merge.field.to_string()),
                Some("shop.geometry.coordinates".to_string()),
                "{debug}"
            );
        }
    }

    #[test]
    fn an_array_that_differs_is_a_merge_in_every_store() {
        for store in every_store() {
            let debug = format!("{store:?}");

            let merge = merge_of(store, &[json!({"tags": [1, 2]}), json!({"tags": [1, 2, 3]})]);

            assert_eq!(merge.map(|merge| merge.field.to_string()), Some("tags".to_string()), "{debug}");
        }
    }

    #[test]
    fn three_records_where_one_disagrees_are_a_merge_counting_all_three_in_every_order_and_every_store() {
        let agreeing = json!({"temperature": 20, "name": "a"});
        let adding = json!({"temperature": 20, "humidity": 0.4});
        let disagreeing = json!({"temperature": 25});
        let orders = [
            [&agreeing, &adding, &disagreeing],
            [&agreeing, &disagreeing, &adding],
            [&adding, &agreeing, &disagreeing],
            [&adding, &disagreeing, &agreeing],
            [&disagreeing, &agreeing, &adding],
            [&disagreeing, &adding, &agreeing],
        ];
        for order in orders {
            for store in every_store() {
                let debug = format!("{store:?}");
                let records_in_order: Vec<serde_json::Value> = order.iter().map(|record| (*record).clone()).collect();

                let merge = merge_of(store, &records_in_order);

                assert_eq!(
                    merge.map(|merge| (merge.records, merge.field.to_string())),
                    Some((records(3), "temperature".to_string())),
                    "{debug} {order:?}"
                );
            }
        }
    }

    #[test]
    fn disagreeing_records_resolved_in_one_batch_are_a_merge_in_every_store() {
        for store in every_store() {
            let (resolver, mappings) = resolver_with(store, &[SIMPLE]);
            let station = urn("urn:ngsi-ld:AirQualityObserved:Station");
            let batch = (0..3)
                .map(|temperature| {
                    Mapped::new(
                        Fragment::builder()
                            .source_data(json!({ "temperature": temperature }))
                            .target_id(station.clone())
                            .position(next_position())
                            .build(),
                        Arc::clone(&mappings[0]),
                    )
                })
                .collect();

            assert!(resolver.resolve_batch(batch).iter().all(Result::is_ok));

            let merge = resolver.assemble(&station).unwrap().merge;
            assert_eq!(merge.map(|merge| merge.records), Some(records(3)), "{:?}", resolver.entity_store);
        }
    }

    #[test]
    fn one_record_on_an_id_assembles_without_a_merge_in_every_store() {
        for store in every_store() {
            let debug = format!("{store:?}");

            assert_eq!(merge_of(store, &[json!({"temperature": 20})]), None, "{debug}");
        }
    }

    #[test]
    fn two_mappings_joined_onto_one_id_assemble_without_a_merge_even_where_they_disagree_in_every_store() {
        for store in every_store() {
            let (resolver, mappings) = resolver_with(store, &[SIMPLE, OTHER]);
            let station = urn("urn:ngsi-ld:AirQualityObserved:Station");

            resolve_each(
                &resolver,
                &[
                    (&mappings[0], &station, json!({"temperature": 20, "name": "Bezigrad"})),
                    (&mappings[1], &station, json!({"temperature": 21, "name": "Center"})),
                ],
            );

            assert_eq!(resolver.assemble(&station).unwrap().merge, None, "{:?}", resolver.entity_store);
        }
    }

    #[test]
    fn a_temporal_mapping_feeding_one_id_from_several_records_assembles_without_a_merge_in_every_store() {
        for store in every_store() {
            let (resolver, mappings) = resolver_with(store, &[TEMPORAL]);
            let station = urn("urn:ngsi-ld:AirQualityObserved:Station");

            resolve_each(
                &resolver,
                &[
                    (&mappings[0], &station, json!({"temperature": 20, "timestamp": "2026-04-03T22:00:20Z"})),
                    (&mappings[0], &station, json!({"temperature": 21, "timestamp": "2026-04-03T22:05:20Z"})),
                ],
            );

            assert_eq!(resolver.assemble(&station).unwrap().merge, None, "{:?}", resolver.entity_store);
        }
    }

    #[test]
    fn a_synthetic_entity_named_by_many_disagreeing_records_assembles_without_a_merge_in_every_store() {
        let document = r#"{
            version: "v4",
            dataModel: "Mountain",
            identity: { entityName: "{{ name }}" },
            attributes: {
                hasCountry: {
                    source: "{{ country }}",
                    type: "Relationship",
                    target: { entity: "Country" },
                    syntheticEntity: { dataModel: "Country", identity: { entityName: "{{ country }}" }, attributes: {} },
                },
            },
        }"#;
        for store in every_store() {
            let (resolver, mappings) = resolver_with(store, &[document]);
            // One shared synthetic entity template is the strictest case: every record's fragment lands
            // on the same mapping id and disagrees on `name`, so only the template's declarer keeps the
            // many-to-one out of the report. The synthetic template comes before the one declaring it.
            let country = Arc::clone(&mappings[0]);
            assert!(country.declarer().is_some());
            let nepal = urn("urn:ngsi-ld:Country:Nepal");

            resolve_each(
                &resolver,
                &[
                    (&country, &nepal, json!({"name": "Everest", "country": "Nepal"})),
                    (&country, &nepal, json!({"name": "Lhotse", "country": "Nepal"})),
                    (&country, &nepal, json!({"name": "Makalu", "country": "Nepal"})),
                ],
            );

            assert_eq!(resolver.assemble(&nepal).unwrap().merge, None, "{:?}", resolver.entity_store);
        }
    }

    #[test]
    fn the_scan_tallies_each_disagreeing_id_once_and_never_an_agreeing_or_single_one() {
        for store in every_store() {
            let (resolver, mappings) = resolver_with(store, &[SIMPLE]);
            let a = urn("urn:ngsi-ld:AirQualityObserved:a");
            let b = urn("urn:ngsi-ld:AirQualityObserved:b");
            let c = urn("urn:ngsi-ld:AirQualityObserved:c");
            resolve_each(
                &resolver,
                &[
                    (&mappings[0], &a, json!({"temperature": 20})),
                    (&mappings[0], &a, json!({"temperature": 21})),
                    (&mappings[0], &b, json!({"temperature": 22})),
                    (&mappings[0], &c, json!({"temperature": 23})),
                    (&mappings[0], &c, json!({"temperature": 23})),
                ],
            );

            let mut losses = AssemblyLosses::new();
            resolver.drive_assembly(1, &mut losses, &mut |_result| ControlFlow::Continue(())).unwrap();

            let entries = losses.merged.into_entries();
            assert_eq!(entries.len(), 1, "{:?}", resolver.entity_store);
            assert_eq!(entries[0].ids.get(), 1, "{:?}", resolver.entity_store);
            assert_eq!(entries[0].exemplar.id, a, "{:?}", resolver.entity_store);
            assert_eq!(entries[0].exemplar.records, records(2), "{:?}", resolver.entity_store);
        }
    }

    /// The merge assembling `cell` reveals after `records` of one static mapping reading exactly
    /// `reads` land on it, in `store`, each record resolved as its own batch.
    fn merge_reading(store: Box<dyn EntityStore>, reads: &[&str], records: &[serde_json::Value]) -> Option<RecordMerge> {
        let mut runner = TemplateRunner::new();
        let entity_name: String = reads.iter().flat_map(|key| ["{{ ", key, " }}"]).collect();
        let document = format!(r#"{{ version: "v4", dataModel: "AirQualityObserved", identity: {{ entityName: "{entity_name}" }}, attributes: {{}} }}"#);
        let mapping = Arc::clone(&compile(&document, Path::new("test.json5"), &mut runner).unwrap().0.entities()[0]);
        assert_eq!(
            mapping.source_reads(),
            &SourceReads::Keys(reads.iter().map(|key| SourceKey::new(key)).collect())
        );
        let resolver = FragmentResolver::new(store, Box::new(DashMapRelationshipStore::new()), runner.resolver());
        let cell = urn("urn:ngsi-ld:AirQualityObserved:cell");
        let fragments: Vec<(&Arc<CompiledEntityTemplate>, &NgsiLdUri, serde_json::Value)> =
            records.iter().map(|record| (&mapping, &cell, record.clone())).collect();
        resolve_each(&resolver, &fragments);
        resolver.assemble(&cell).unwrap().merge
    }

    #[test]
    fn records_disagreeing_only_on_a_level_the_mapping_never_reads_assemble_without_a_merge_in_every_store() {
        let records = [
            json!({"cell": "srbw", "level": 2, "temperature": 280.1}),
            json!({"cell": "srbw", "level": 10, "wind_u": 3.2}),
        ];
        for store in every_store() {
            let debug = format!("{store:?}");

            assert_eq!(merge_reading(store, &["cell", "temperature", "wind_u"], &records), None, "{debug}");
        }
    }

    #[test]
    fn the_same_records_are_a_merge_once_the_mapping_reads_the_level_in_every_store() {
        let records = [
            json!({"cell": "srbw", "level": 2, "temperature": 280.1}),
            json!({"cell": "srbw", "level": 10, "wind_u": 3.2}),
        ];
        for store in every_store() {
            let debug = format!("{store:?}");

            let merge = merge_reading(store, &["cell", "level", "temperature", "wind_u"], &records);

            assert_eq!(merge.map(|merge| merge.field.to_string()), Some("level".to_string()), "{debug}");
        }
    }

    #[test]
    fn the_earliest_read_field_is_named_in_every_order_and_every_store_when_an_unread_one_disagrees_too() {
        let first = json!({"a": 1, "b": 1, "c": 1});
        let second = json!({"a": 2, "b": 1, "c": 2});
        let third = json!({"a": 3, "b": 1, "c": 1});
        let orders = [
            [&first, &second, &third],
            [&first, &third, &second],
            [&second, &first, &third],
            [&second, &third, &first],
            [&third, &first, &second],
            [&third, &second, &first],
        ];
        for order in orders {
            for store in every_store() {
                let debug = format!("{store:?}");
                let records: Vec<serde_json::Value> = order.iter().map(|record| (*record).clone()).collect();

                let merge = merge_reading(store, &["b", "c"], &records);

                assert_eq!(merge.map(|merge| merge.field.to_string()), Some("c".to_string()), "{debug} {order:?}");
            }
        }
    }

    /// A temporal mapping whose `observedAt` template fails on a record with a null `ts`.
    const TRIMMED_TIMESTAMP: &str = r#"{
        version: "v4",
        dataModel: "Thing",
        identity: { entityName: "{{ id }}" },
        attributes: {
            temperature: {
                source: "{{ t }}",
                properties: { observedAt: { source: "{{ ts | trim }}" } },
            },
        },
    }"#;

    /// Resolves each `(input, record)` of `arrivals`, in order, onto one id through the one `SIMPLE`
    /// mapping in `store`, each as its own batch and as the next record of the input at `input` in the
    /// manifest, then returns the record the id kept and the merge assembling it reveals.
    fn kept_over_inputs(store: Box<dyn EntityStore>, arrivals: &[(u32, serde_json::Value)]) -> (serde_json::Value, Option<RecordMerge>) {
        let (resolver, mappings) = resolver_with(store, &[SIMPLE]);
        let station = urn("urn:ngsi-ld:AirQualityObserved:Station");
        for (arrival, (input, record)) in arrivals.iter().enumerate() {
            let batch = vec![Mapped::new(
                Fragment::builder()
                    .source_data(record.clone())
                    .target_id(station.clone())
                    .position(SourcePosition::first_of(*input).advanced(arrival))
                    .build(),
                Arc::clone(&mappings[0]),
            )];
            assert!(resolver.resolve_batch(batch).iter().all(Result::is_ok));
        }
        let assembled = resolver.assemble(&station).unwrap();
        (serde_json::Value::clone(assembled.units[0].fragments()[0].record()), assembled.merge)
    }

    #[test]
    fn a_field_two_inputs_disagree_on_keeps_the_first_input_s_value_and_is_reported_in_either_order_of_arrival_and_every_store() {
        let north = json!({"temperature": 20});
        let south = json!({"temperature": 21, "humidity": 0.4});
        // The second case swaps the two inputs in the manifest.
        for (north_input, south_input, kept) in [(0, 1, 20), (1, 0, 21)] {
            let arrivals = [(north_input, north.clone()), (south_input, south.clone())];
            for order in [[0, 1], [1, 0]] {
                for store in current_state_stores() {
                    let debug = format!("{store:?} {order:?} {north_input}");

                    let (record, merge) = kept_over_inputs(store, &order.map(|index| arrivals[index].clone()));

                    assert_eq!(record, json!({"temperature": kept, "humidity": 0.4}), "{debug}");
                    assert_eq!(
                        merge,
                        Some(RecordMerge {
                            id: urn("urn:ngsi-ld:AirQualityObserved:Station"),
                            entity_type: name("AirQualityObserved").into(),
                            records: records(2),
                            field: FieldPath::new(&["temperature"]),
                        }),
                        "{debug}"
                    );
                }
            }
        }
    }

    #[test]
    fn three_inputs_keep_the_earliest_input_s_value_and_take_a_field_only_a_later_one_holds_in_every_order_of_arrival_and_store() {
        let inputs = [
            (0, json!({"temperature": 20})),
            (1, json!({"temperature": 21, "humidity": 0.4})),
            (2, json!({"temperature": 22, "humidity": 0.4, "pressure": 1013})),
        ];
        for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            for store in current_state_stores() {
                let debug = format!("{store:?} {order:?}");

                let (record, merge) = kept_over_inputs(store, &order.map(|index| inputs[index].clone()));

                assert_eq!(record, json!({"temperature": 20, "humidity": 0.4, "pressure": 1013}), "{debug}");
                assert_eq!(
                    merge.map(|merge| (merge.records, merge.field.to_string())),
                    Some((records(3), "temperature".to_string())),
                    "{debug}"
                );
            }
        }
    }

    #[test]
    fn inputs_that_only_add_fields_to_one_another_assemble_without_a_merge_in_every_store() {
        for store in current_state_stores() {
            let debug = format!("{store:?}");

            let (record, merge) = kept_over_inputs(store, &[(1, json!({"humidity": 0.4})), (0, json!({"temperature": 20}))]);

            assert_eq!(record, json!({"temperature": 20, "humidity": 0.4}), "{debug}");
            assert_eq!(merge, None, "{debug}");
        }
    }

    /// Resolves `records` of [`TRIMMED_TIMESTAMP`] onto one id in `store`, each as its own batch, then
    /// drives assembly, returning the records the id kept and what the scan found lost.
    fn discards_of(store: Box<dyn EntityStore>, records: &[serde_json::Value]) -> (Vec<serde_json::Value>, AssemblyLosses) {
        let (resolver, mappings) = resolver_with(store, &[TRIMMED_TIMESTAMP]);
        let thing = urn("urn:ngsi-ld:Thing:A");
        let fragments: Vec<(&Arc<CompiledEntityTemplate>, &NgsiLdUri, serde_json::Value)> =
            records.iter().map(|record| (&mappings[0], &thing, record.clone())).collect();
        resolve_each(&resolver, &fragments);

        let mut kept = Vec::new();
        let mut losses = AssemblyLosses::new();
        resolver
            .drive_assembly(8, &mut losses, &mut |result| {
                // The records are copied out of the assemblies the callback only borrows the parts of.
                kept.extend(
                    result
                        .unwrap()
                        .into_parts()
                        .fragments
                        .into_iter()
                        .map(|fragment| serde_json::Value::clone(fragment.record())),
                );
                ControlFlow::Continue(())
            })
            .unwrap();
        (kept, losses)
    }

    fn current_state_stores() -> [Box<dyn EntityStore>; 2] {
        [Box::new(DashMapLatestEntityStore::new()), Box::new(RedbLatestEntityStore::new().unwrap())]
    }

    #[test]
    fn a_record_whose_observed_at_template_fails_after_a_timestamped_one_is_reported_as_discarded() {
        let timestamped = json!({"id": "A", "t": 20, "ts": "2026-10-25T08:00:00Z"});
        let failing = json!({"id": "A", "t": 21, "ts": null});
        for store in current_state_stores() {
            let (kept, losses) = discards_of(store, &[timestamped.clone(), failing.clone()]);

            assert_eq!(kept, slice::from_ref(&timestamped));
            let entries = losses.discarded.into_entries();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].entity, urn("urn:ngsi-ld:Thing:A"));
            assert_eq!(entries[0].records, records(1));
            assert_eq!(entries[0].error.location.site, TemplateSite::ObservedAt);
        }
    }

    #[test]
    fn a_record_whose_observed_at_template_fails_before_a_timestamped_one_is_reported_as_discarded() {
        let failing = json!({"id": "A", "t": 21, "ts": null});
        let timestamped = json!({"id": "A", "t": 20, "ts": "2026-10-25T08:00:00Z"});
        for store in current_state_stores() {
            let (kept, losses) = discards_of(store, &[failing.clone(), timestamped.clone()]);

            assert_eq!(kept, slice::from_ref(&timestamped));
            let entries = losses.discarded.into_entries();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].records, records(1));
        }
    }

    #[test]
    fn a_failing_record_that_keeps_the_slot_is_left_for_the_extractor_to_report() {
        let failing = json!({"id": "A", "t": 21, "ts": null});
        for store in current_state_stores() {
            let (kept, losses) = discards_of(store, slice::from_ref(&failing));

            assert_eq!(kept, slice::from_ref(&failing));
            assert!(losses.discarded.is_empty());
        }
    }

    #[test]
    fn a_record_whose_observed_at_reads_as_no_instant_is_tallied_whether_it_arrives_before_or_after_a_readable_one() {
        let readable = json!({"id": "A", "t": 20, "ts": "2026-10-25T08:00:00Z"});
        let unreadable = json!({"id": "A", "t": 21, "ts": "soon"});
        for order in [[&readable, &unreadable], [&unreadable, &readable]] {
            for store in current_state_stores() {
                let arrivals = order.map(Clone::clone);
                let (kept, losses) = discards_of(store, &arrivals);

                assert_eq!(kept, slice::from_ref(&readable));
                assert!(losses.discarded.is_empty());
                let entries = losses.unreadable.into_entries();
                assert_eq!(entries.len(), 1);
                assert_eq!((entries[0].example.as_str(), entries[0].records), ("soon", records(1)));
            }
        }
    }

    #[test]
    fn an_unreadable_record_that_keeps_the_slot_is_left_for_the_extractor_to_report() {
        let unreadable = json!({"id": "A", "t": 21, "ts": "soon"});
        for store in current_state_stores() {
            let (kept, losses) = discards_of(store, slice::from_ref(&unreadable));

            assert_eq!(kept, slice::from_ref(&unreadable));
            assert!(losses.unreadable.is_empty());
        }
    }

    #[test]
    fn records_without_a_failing_template_report_no_discards() {
        let earlier = json!({"id": "A", "t": 20, "ts": "2026-10-25T08:00:00Z"});
        let later = json!({"id": "A", "t": 21, "ts": "2026-10-25T09:00:00Z"});
        for store in current_state_stores() {
            let (kept, losses) = discards_of(store, &[earlier.clone(), later.clone()]);

            assert_eq!(kept, slice::from_ref(&later));
            assert!(losses.discarded.is_empty());
            assert!(losses.unreadable.is_empty());
        }
    }
}
