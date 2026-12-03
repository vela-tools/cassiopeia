use crate::{
    edge_repeats::EdgeRepeats,
    entity_store::{
        observations::{Observations, RecordRanking},
        record_timestamp::RecordTimestamp,
        retention::Retention,
        store::EntityStore,
        write_batch::WriteBatches,
    },
    error::{ResolverError, Result},
    fragment_sink::FragmentSink,
    mapping_id::MappingId,
    mapping_registry::MappingRegistry,
    observed_at_failures::ObservedAtFailures,
    relationship_store::{relationship_edge::RelationshipEdge, store::RelationshipStore},
    store_batch_failure::StoreBatchFailure,
    store_write_strategy::StoreWriteStrategy,
};
use ahash::RandomState;
use cassiopeia_common::parallelism::Parallelism;
use cassiopeia_ir::{fragment::Fragment, mapped::Mapped, relationship_object::RelationshipObject, source_position::SourcePosition};
use cassiopeia_mapping::{
    compiled::compiled_entity_template::CompiledEntityTemplate,
    observation_plan::ObservationPlan,
    rendered_observations::RenderedObservations,
    template::{input_reading::InputReading, resolver::TemplateResolver},
};
use cassiopeia_ngsi_ld::{entity::ngsi_ld_uri::NgsiLdUri, value::time_reading::TimeReading};
use dashmap::{DashMap, mapref::entry::Entry};
use std::{sync::Arc, time::Duration};

/// Standard implementation of the [`FragmentSink`] and
/// [`EntitySource`](crate::entity_source::EntitySource) traits.
///
/// Uses pluggable entity and relationship stores to handle fragment storage and relationship tracking
/// while fragments are stored, then assembles complete entities on request. This module owns the
/// write path; the read-back path lives in [`entity_assembly`](crate::entity_assembly).
///
/// # Mapping tracking
///
/// Instead of a per-id map of `Arc<CompiledEntityTemplate>`, the resolver keeps a compact [`MappingRegistry`] of
/// O(M) entries and stores the resulting [`MappingId`] alongside each fragment. This handles the
/// multi-input case where two inputs produce fragments of the same NGSI-LD entity type under
/// different mappings: each mapping gets its own id, read back during assembly.
///
/// # Temporality
///
/// Temporality is an attribute concern (ETSI GS CIM 009 v1.9.1 clause 4.5.5): the store keys by the
/// base entity id and every mapping and every observation of one id merges into one assembly. A
/// current-state store ranks a temporal mapping's records, so each distinct `observedAt` template of
/// the mapping is read once per record and passed to it; a series store keeps every observation and
/// is passed none.
#[derive(Clone)]
pub struct FragmentResolver {
    pub(crate) entity_store: Box<dyn EntityStore>,
    pub(crate) relationship_store: Box<dyn RelationshipStore>,
    pub(crate) mapping_registry: Arc<MappingRegistry>,
    pub(crate) resolver: TemplateResolver,
    pub(crate) parallelism: Parallelism,
    write_strategy: StoreWriteStrategy,
    /// Which records the entity store keeps, which decides whether a record's observation times are
    /// read.
    pub(crate) retention: Retention,
    /// Deduplicates a temporal mapping's identical edges so a static relationship declared on every
    /// observation does not accumulate one duplicate per observation under the base-id key. Each edge
    /// is kept with the earliest position it was given at so far, since the fragments of a batch
    /// arrive in whatever order their threads finish them.
    temporal_edge_dedup: Arc<DashMap<RelationshipEdge, SourcePosition, RandomState>>,
    /// The first failure of each mapping's `observedAt` template, for reporting the records a
    /// current-state store discards because of it.
    pub(crate) observed_at_failures: Arc<ObservedAtFailures>,
    /// Numbers the batches the resolver writes, in the order it writes them.
    pub(crate) write_batches: Arc<WriteBatches>,
}

impl FragmentResolver {
    /// Creates a resolver over the given stores and the shared template resolver.
    ///
    /// The resolver is used to read each fragment's `observedAt` value; it is the same engine the
    /// expander compiled its templates against.
    #[must_use]
    pub fn new(entity_store: Box<dyn EntityStore>, relationship_store: Box<dyn RelationshipStore>, resolver: TemplateResolver) -> FragmentResolver {
        let write_strategy = entity_store.write_strategy().combine(relationship_store.write_strategy());
        let retention = entity_store.retention();

        FragmentResolver {
            entity_store,
            relationship_store,
            mapping_registry: Arc::new(MappingRegistry::new()),
            resolver,
            parallelism: Parallelism::Parallel,
            write_strategy,
            retention,
            temporal_edge_dedup: Arc::new(DashMap::with_hasher(RandomState::new())),
            observed_at_failures: Arc::new(ObservedAtFailures::new()),
            write_batches: Arc::new(WriteBatches::new()),
        }
    }

    /// How a record of the mapping `mapping_id`, ranked as `plan` ranks it, ranks against the
    /// mapping's other records, given what its `observedAt` templates rendered and the instances it
    /// names, or `None` when it is not ranked.
    ///
    /// A rendered time is read in the zone the record's input states for a time written without one.
    /// A failed template ranks the record as carrying no instant under it, and its failure is kept
    /// for the report that names the records a current-state store releases because of it.
    pub(crate) fn record_ranking(&self, mapping_id: MappingId, plan: &ObservationPlan, observed: Option<RenderedObservations>) -> RecordRanking {
        observed.map_or(RecordRanking::Unranked, |rendered| {
            let (times, instances, zone) = rendered.into_parts();
            let reading = TimeReading {
                format: None,
                zone: zone.as_ref(),
            };
            let timestamps = times.into_iter().map(|rendered| match rendered {
                Ok(value) => RecordTimestamp::read(value, reading),
                Err(error) => {
                    self.observed_at_failures.record(mapping_id, error);
                    RecordTimestamp::Unresolvable
                }
            });
            RecordRanking::Ranked(Observations::of(timestamps, plan.slot_templates(), instances, reading))
        })
    }

    /// Registers `mapping` read with `reading` before any of its fragments arrive.
    ///
    /// A mapping's id is handed out when it is first met, and the mappings joined onto one entity
    /// are ordered by id. The inputs of a run stream their fragments in concurrently, so the run
    /// registers every input's mappings up front, in the order of the manifest, to give them ids, and
    /// the joined entities their order, in that order on every run.
    pub fn register(&self, mapping: &Arc<CompiledEntityTemplate>, reading: &InputReading) {
        self.mapping_registry.intern(mapping, reading);
    }

    /// Sets whether batch preparation runs across threads.
    #[must_use]
    pub const fn with_parallelism(mut self, parallelism: Parallelism) -> FragmentResolver {
        self.parallelism = parallelism;
        self
    }

    /// Builds the parent-child edges the fragment at `position` records, keyed on base identifiers, in the
    /// order its record names their targets, keeping the repeats `repeats` says.
    ///
    /// A temporal mapping re-declares its static relationships on every observation, so an identical
    /// edge from a temporal mapping is written only when no fragment earlier in the source has given
    /// it yet, and every later fragment's repeat is dropped before it reaches the store. A fragment
    /// that comes earlier in the source than the repeat written before it writes the edge again, so
    /// the store reads the target back at its earliest place, and the fragment that first gives an
    /// edge writes each of its own repeats, which the store keeps. A non-temporal mapping writes every
    /// edge, and the store leaves out a target an earlier fragment gave.
    pub(crate) fn build_edges(
        &self,
        base_id: &NgsiLdUri,
        objects: Vec<RelationshipObject>,
        repeats: EdgeRepeats,
        position: SourcePosition,
    ) -> Vec<RelationshipEdge> {
        let mut edges = Vec::with_capacity(objects.len());
        for object in objects {
            // The store key is the relationship key's text form: a bare name for a top-level
            // relationship, dotted segments for a nested one, and `name#index` for one instance of a
            // multi-attribute relationship, so the store groups each instance's objects apart, as it
            // does those beneath each dataset's instance, `name{dataset}`.
            let edge = RelationshipEdge {
                // Every edge of the fragment owns its own copy of the entity holding it.
                parent: base_id.clone(),
                property: object.key().to_string(),
                child: object.into_object(),
            };

            let written = match repeats {
                EdgeRepeats::Written => true,
                EdgeRepeats::EarliestOnly => self.is_earliest_repeat(&edge, position),
            };
            if written {
                edges.push(edge);
            }
        }
        edges
    }

    /// Whether `edge`, which a temporal mapping gives at `position`, comes no later in the source than
    /// every repeat of it given so far, keeping `position` as the earliest when it does: the fragment
    /// at the earliest place may give the edge again, as a route passing one stop twice names it
    /// twice (ETSI GS CIM 009 v1.9.1 clause 4.5.22).
    fn is_earliest_repeat(&self, edge: &RelationshipEdge, position: SourcePosition) -> bool {
        // A repeat, which every observation after the first is, is looked up without copying the
        // edge into a key.
        if let Some(mut earliest) = self.temporal_edge_dedup.get_mut(edge) {
            return Self::keep_if_no_later(&mut earliest, position);
        }
        // The map owns its key, while the fragment keeps the edge to write.
        match self.temporal_edge_dedup.entry(edge.clone()) {
            Entry::Occupied(mut earliest) => Self::keep_if_no_later(earliest.get_mut(), position),
            Entry::Vacant(first) => {
                first.insert(position);
                true
            }
        }
    }

    /// Whether `position` comes no later than `earliest`, which it then replaces.
    fn keep_if_no_later(earliest: &mut SourcePosition, position: SourcePosition) -> bool {
        let no_later = position <= *earliest;
        if no_later {
            *earliest = position;
        }
        no_later
    }
}

/// Timing of the distinct phases in one resolver batch.
#[derive(Debug, Clone, Copy, Default)]
pub struct ResolveBatchTiming {
    /// Time spent extracting timestamps, preparing relationships, and interning mappings.
    pub preparation: Duration,
    /// Time spent writing relationship state to the relationship store.
    pub relationship_write: Duration,
    /// Time spent writing fragments to the entity store.
    pub entity_write: Duration,
}

impl ResolveBatchTiming {
    /// Returns the time spent in store operations, excluding resolver preparation.
    #[must_use]
    pub const fn store_write(self) -> Duration {
        self.relationship_write.saturating_add(self.entity_write)
    }
}

impl FragmentResolver {
    /// Resolves a batch and returns timing for preparation and the two store writes.
    ///
    /// The store timings intentionally describe the complete store operation. They do not claim to be
    /// commit-only timings: a backend may spend part of that interval opening a transaction, merging
    /// values, encoding data, or waiting for a writer before its commit call.
    ///
    /// The coalesced path splits each fragment into the side-effects to commit
    /// (the private `prepare_fragments`, in [`coalesced_batch`](crate::coalesced_batch)), then flushes the relationship and
    /// entity stores once each. This turns an O(N) disk-backed run into O(batches) round-trips without
    /// changing single-fragment semantics. Stores that take concurrent writes take the concurrent
    /// path instead ([`concurrent_batch`](crate::concurrent_batch)), which writes every fragment of
    /// the batch in parallel, in whatever order the threads finish them: a store whose outcome
    /// depends on the order of an entity's records restores it from the positions the writes carry.
    ///
    /// The results hold one entry per fragment.
    #[must_use]
    pub fn resolve_batch_timed(&self, fragments: Vec<Mapped<Fragment>>) -> (Vec<Result<()>>, ResolveBatchTiming) {
        if self.write_strategy == StoreWriteStrategy::Concurrent {
            return self.resolve_batch_concurrent(fragments);
        }

        let (prepared, preparation) = self.prepare_fragments(fragments);
        let count = prepared.len();
        let (rel_failure, relationship_write) = self.write_relationship_edges(&prepared);
        let (ent_failure, entity_write) = self.write_entity_fragments(prepared, self.write_batches.next());

        // A store batch is all-or-nothing, so fan the failure across every fragment that contributed.
        // Sharing it keeps every fragment's result pointing at the same typed failure rather than at
        // a copy of its rendered text.
        let final_results = match StoreBatchFailure::of(rel_failure, ent_failure) {
            Some(failure) => {
                let failure = Arc::new(failure);
                (0..count).map(|_| Err(ResolverError::BatchFailure { source: Arc::clone(&failure) })).collect()
            }
            None => (0..count).map(|_| Ok(())).collect(),
        };

        (
            final_results,
            ResolveBatchTiming {
                preparation,
                relationship_write,
                entity_write,
            },
        )
    }

    /// Interns every distinct pair of mapping and input reading in `readings`, keyed by the
    /// addresses of both, and returns the resulting table.
    ///
    /// A run wires one `Arc<CompiledEntityTemplate>` per mapping file and one reading per input, and clones
    /// both onto every fragment an input produces, so the table holds a single entry in practice and
    /// a linear scan beats any map. Interning once per batch instead of once per fragment is what
    /// keeps every worker off the registry's one matching shard.
    pub(crate) fn intern_distinct<'a>(
        &self,
        readings: impl Iterator<Item = (&'a Arc<CompiledEntityTemplate>, &'a InputReading)>,
    ) -> Vec<((usize, usize), MappingId)> {
        let mut interned: Vec<((usize, usize), MappingId)> = Vec::new();
        for (mapping, reading) in readings {
            let key = Self::reading_key(mapping, reading);
            if interned.iter().any(|(known, _)| *known == key) {
                continue;
            }
            interned.push((key, self.mapping_registry.intern(mapping, reading)));
        }
        interned
    }

    /// Reads the id of a mapping read with `reading` out of a table built by
    /// [`intern_distinct`](FragmentResolver::intern_distinct), interning through the registry for a
    /// pair the table does not cover.
    pub(crate) fn interned_id(&self, interned: &[((usize, usize), MappingId)], mapping: &Arc<CompiledEntityTemplate>, reading: &InputReading) -> MappingId {
        let key = Self::reading_key(mapping, reading);
        interned
            .iter()
            .find(|(known, _)| *known == key)
            .map_or_else(|| self.mapping_registry.intern(mapping, reading), |(_, id)| *id)
    }

    /// The addresses a mapping and the reading it reads a fragment with are told apart by.
    fn reading_key(mapping: &Arc<CompiledEntityTemplate>, reading: &InputReading) -> (usize, usize) {
        (Arc::as_ptr(mapping) as usize, reading.address())
    }
}

impl FragmentSink for FragmentResolver {
    fn resolve(&self, fragment: Mapped<Fragment>) -> Result<()> {
        let mapping_id = self.mapping_registry.intern(fragment.template(), fragment.inner().reading());
        self.write_prepared(self.prepare(fragment, mapping_id), self.write_batches.next())
    }

    fn resolve_batch(&self, fragments: Vec<Mapped<Fragment>>) -> Vec<Result<()>> {
        self.resolve_batch_timed(fragments).0
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        edge_repeats::EdgeRepeats,
        entity_source::EntitySource,
        entity_store::{
            dashmap_latest_store::DashMapLatestEntityStore,
            observations::{Observations, RecordRanking},
            record_timestamp::RecordTimestamp,
            redb_latest_store::RedbLatestEntityStore,
            store::EntityStore,
        },
        fragment_resolver::FragmentResolver,
        fragment_sink::FragmentSink,
        mapping_id::MappingId,
        observed_at_failures::tests::failure,
        relationship_store::{dashmap_store::DashMapRelationshipStore, redb_store::RedbRelationshipStore, store::RelationshipStore},
        test_order::next_position,
    };
    use cassiopeia_ir::{
        fragment::Fragment,
        instance_index::InstanceIndex,
        mapped::Mapped,
        path_step::PathStep,
        relationship_key::RelationshipKey,
        relationship_object::RelationshipObject,
        relationship_path::RelationshipPath,
        relationships::InstanceObjects,
        source_position::SourcePosition,
    };
    use cassiopeia_mapping::{
        compiled::compiled_entity_template::CompiledEntityTemplate,
        observed_at::ObservedAt,
        rendered_observations::RenderedObservations,
        template::{input_reading::InputReading, runner::TemplateRunner},
    };
    use cassiopeia_mapping_v4::read::compile;
    use cassiopeia_ngsi_ld::{
        entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri},
        value::time_reading::TimeReading,
    };
    use pretty_assertions::{assert_eq, assert_ne};
    use serde_json::{Map, json};
    use smallvec::smallvec;
    use std::{path::Path, sync::Arc, time::Duration};

    const SIMPLE: &str = r#"{
        version: "v4",
        dataModel: "AirQualityObserved",
        identity: { entityName: "Station-{{ id }}" },
        attributes: { temperature: { source: "{{ temperature }}" } },
    }"#;

    const SECOND_MODEL: &str = r#"{
        version: "v4",
        dataModel: "WeatherObserved",
        identity: { entityName: "Station-{{ id }}" },
        attributes: { humidity: { source: "{{ humidity }}" } },
    }"#;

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

    /// Loads every mapping into one runner so a single resolver serves them all, over a
    /// current-state store.
    fn latest_resolver(documents: &[&str]) -> (FragmentResolver, Vec<Arc<CompiledEntityTemplate>>) {
        let mut runner = TemplateRunner::new();
        let mappings: Vec<Arc<CompiledEntityTemplate>> = documents
            .iter()
            .map(|document| Arc::clone(&compile(document, Path::new("test.json5"), &mut runner).unwrap().0.entities()[0]))
            .collect();
        let resolver = runner.resolver();
        let fragment_resolver = FragmentResolver::new(Box::new(DashMapLatestEntityStore::new()), Box::new(DashMapRelationshipStore::new()), resolver);
        (fragment_resolver, mappings)
    }

    fn urn(value: &str) -> NgsiLdUri {
        value.parse().unwrap()
    }

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).unwrap()
    }

    #[test]
    fn a_temporal_mapping_deduplicates_a_repeated_static_relationship_edge() {
        // A temporal mapping declaring a static relationship on every observation must record the edge
        // once, not once per observation, under the base-id key.
        let (resolver, mappings) = latest_resolver(&[TEMPORAL]);
        let station = urn("urn:ngsi-ld:Station:1");
        let site = urn("urn:ngsi-ld:Site:9");

        for timestamp in ["2026-04-03T22:00:20Z", "2026-04-03T22:05:20Z", "2026-04-03T22:10:20Z"] {
            let context = RelationshipObject::new(RelationshipKey::Path(RelationshipPath::flat(name("hasSite"))), site.clone());
            resolver
                .resolve(Mapped::new(
                    Fragment::builder()
                        .source_data(json!({"temperature": 20, "timestamp": timestamp}))
                        .target_id(station.clone())
                        .position(next_position())
                        .objects(vec![context])
                        .build(),
                    Arc::clone(&mappings[0]),
                ))
                .unwrap();
        }

        let mut units = resolver.assemble(&station).unwrap().units;
        assert_eq!(units.len(), 1);
        assert_eq!(
            units.remove(0).relationships().top_level().get(&name("hasSite")).map(Vec::as_slice),
            Some(&[site][..])
        );
    }

    #[test]
    fn a_temporal_mapping_keeps_one_observation_s_repeated_target_and_drops_a_later_observation_s() {
        // A loop route names its first stop twice; the next observation repeats the route.
        let (resolver, mappings) = latest_resolver(&[TEMPORAL]);
        let station = urn("urn:ngsi-ld:Station:1");
        let route = ["urn:ngsi-ld:Stop:A", "urn:ngsi-ld:Stop:B", "urn:ngsi-ld:Stop:A"];

        for timestamp in ["2026-04-03T22:00:20Z", "2026-04-03T22:05:20Z"] {
            let stops = route
                .iter()
                .map(|stop| RelationshipObject::new(RelationshipKey::Path(RelationshipPath::flat(name("route"))), urn(stop)))
                .collect();
            resolver
                .resolve(Mapped::new(
                    Fragment::builder()
                        .source_data(json!({"temperature": 20, "timestamp": timestamp}))
                        .target_id(station.clone())
                        .position(next_position())
                        .objects(stops)
                        .build(),
                    Arc::clone(&mappings[0]),
                ))
                .unwrap();
        }

        let mut units = resolver.assemble(&station).unwrap().units;
        assert_eq!(units.remove(0).relationships().top_level().get(&name("route")), Some(&route.map(urn).to_vec()));
    }

    /// How many times each pair of stores resolves the same batch, so an order that changed between
    /// runs would show.
    const RUNS: usize = 20;

    /// How many records an interleaved batch holds: enough to spread one batch over many threads.
    const RECORDS: usize = 400;

    /// The stores a run pairs on each entity store.
    fn store_pairs() -> [(Box<dyn EntityStore>, Box<dyn RelationshipStore>); 2] {
        [
            (Box::new(DashMapLatestEntityStore::new()), Box::new(DashMapRelationshipStore::new())),
            (Box::new(RedbLatestEntityStore::new().unwrap()), Box::new(RedbRelationshipStore::new().unwrap())),
        ]
    }

    /// The station every third record of an interleaved batch describes.
    fn station() -> NgsiLdUri {
        urn("urn:ngsi-ld:Station:S1")
    }

    /// Resolves [`RECORDS`] records, in the order of the source, as one batch through `document` over
    /// `stores`: every third record describes [`station`], numbered among its records as the
    /// argument `links` is given, and the others describe stations of their own.
    fn resolve_interleaved(
        stores: (Box<dyn EntityStore>, Box<dyn RelationshipStore>),
        document: &str,
        links: impl Fn(usize) -> Vec<RelationshipObject>,
    ) -> FragmentResolver {
        let mut runner = TemplateRunner::new();
        let mapping = Arc::clone(&compile(document, Path::new("test.json5"), &mut runner).unwrap().0.entities()[0]);
        let (entity_store, relationship_store) = stores;
        let resolver = FragmentResolver::new(entity_store, relationship_store, runner.resolver());
        let first = SourcePosition::first_of(0);
        let batch = (0..RECORDS)
            .map(|record| {
                let target = if record % 3 == 0 {
                    station()
                } else {
                    urn(&format!("urn:ngsi-ld:Station:other-{record}"))
                };
                let fragment = Fragment::builder()
                    .source_data(json!({"temperature": record, "timestamp": "2026-04-03T22:00:20Z"}))
                    .target_id(target)
                    .position(first.advanced(record))
                    .objects(links(record / 3))
                    .build();
                Mapped::new(fragment, Arc::clone(&mapping))
            })
            .collect();
        assert!(resolver.resolve_batch(batch).iter().all(Result::is_ok));
        resolver
    }

    /// The child links `targets` under `key`, in the order given.
    fn links_to(key: &RelationshipKey, targets: impl IntoIterator<Item = String>) -> Vec<RelationshipObject> {
        targets.into_iter().map(|target| RelationshipObject::new(key.clone(), urn(&target))).collect()
    }

    /// Every target `targets` gives the records of [`station`], in the order of the source: each at
    /// the place of the earliest record that names it, as often as that record names it.
    fn in_source_order(targets: impl Fn(usize) -> Vec<String>) -> Vec<NgsiLdUri> {
        let mut ordered: Vec<NgsiLdUri> = Vec::new();
        for record in 0..RECORDS.div_ceil(3) {
            let earlier = ordered.len();
            for target in targets(record) {
                let target = urn(&target);
                if !ordered.iter().take(earlier).any(|known| *known == target) {
                    ordered.push(target);
                }
            }
        }
        ordered
    }

    #[test]
    fn the_targets_several_records_give_one_entity_follow_the_source_in_every_run_and_store() {
        let served_by = RelationshipKey::Path(RelationshipPath::flat(name("servedBy")));
        let building = RelationshipKey::Path(RelationshipPath::flat(name("building")));
        let airports = RelationshipKey::Instance {
            attribute: name("servesAirports"),
            index: InstanceIndex::from(1),
        };
        let character = RelationshipPath::flat(name("hasLeadActor")).push_step(PathStep::new(name("playsCharacter")));
        // Each record names targets some earlier record named too, in another order.
        let served_lines = |record: usize| {
            vec![
                format!("urn:ngsi-ld:Line:L{}", record * 7 % 11),
                format!("urn:ngsi-ld:Line:L{}", record * 3 % 11),
            ]
        };
        let buildings = |record: usize| vec![format!("urn:ngsi-ld:Building:B{}", record % 4)];
        let airport = |record: usize| vec![format!("urn:ngsi-ld:Airport:A{}", record * 5 % 7)];
        let characters = |record: usize| vec![format!("urn:ngsi-ld:Character:C{}", record * 2 % 9)];
        let record_links = |record: usize| {
            let mut given = links_to(&served_by, served_lines(record));
            given.extend(links_to(&building, buildings(record)));
            given.extend(links_to(&airports, airport(record)));
            given.extend(links_to(&RelationshipKey::Path(character.clone()), characters(record)));
            given
        };

        for _ in 0..RUNS {
            for stores in store_pairs() {
                let resolver = resolve_interleaved(stores, SIMPLE, record_links);

                let units = resolver.assemble(&station()).unwrap().units;
                assert_eq!(units.len(), 1);
                let relationships = units[0].relationships();
                assert_eq!(relationships.top_level().get(&name("servedBy")), Some(&in_source_order(served_lines)));
                assert_eq!(relationships.top_level().get(&name("building")), Some(&in_source_order(buildings)));
                assert_eq!(
                    relationships.instances().as_ref().and_then(|instances| instances.get(&name("servesAirports"))),
                    Some(&InstanceObjects::from([(InstanceIndex::from(1), in_source_order(airport))]))
                );
                assert_eq!(
                    relationships.nested().as_ref().and_then(|nested| nested.get(&character)),
                    Some(&in_source_order(characters))
                );
            }
        }
    }

    #[test]
    fn a_temporal_mapping_s_repeated_target_stands_at_its_earliest_record_in_every_run_and_store() {
        let site = RelationshipKey::Path(RelationshipPath::flat(name("hasSite")));
        // The records alternate between two sites, so the first site stands first only when the
        // repeat kept is the earliest, not the first to reach the resolver.
        let sites = |record: usize| vec![format!("urn:ngsi-ld:Site:T{}", record % 2)];

        for _ in 0..RUNS {
            for stores in store_pairs() {
                let resolver = resolve_interleaved(stores, TEMPORAL, |record| links_to(&site, sites(record)));

                let mut units = resolver.assemble(&station()).unwrap().units;
                assert_eq!(units.len(), 1);
                assert_eq!(
                    units.remove(0).relationships().top_level().get(&name("hasSite")),
                    Some(&vec![urn("urn:ngsi-ld:Site:T0"), urn("urn:ngsi-ld:Site:T1")])
                );
            }
        }
    }

    #[test]
    fn every_edge_a_fragment_records_is_held_by_the_fragment_s_own_entity() {
        let (resolver, _) = latest_resolver(&[TEMPORAL]);
        let station = station();
        let objects = vec![
            RelationshipObject::new(RelationshipKey::Path(RelationshipPath::flat(name("hasSite"))), urn("urn:ngsi-ld:Site:9")),
            RelationshipObject::new(
                RelationshipKey::Instance {
                    attribute: name("operatedBy"),
                    index: InstanceIndex::from(1),
                },
                urn("urn:ngsi-ld:Operator:O1"),
            ),
        ];

        let edges = resolver.build_edges(&station, objects, EdgeRepeats::Written, SourcePosition::first_of(0));

        assert_eq!(
            edges
                .iter()
                .map(|edge| (edge.parent.to_string(), edge.property.clone(), edge.child.to_string()))
                .collect::<Vec<_>>(),
            [
                (station.to_string(), "hasSite".to_owned(), "urn:ngsi-ld:Site:9".to_owned()),
                (station.to_string(), "operatedBy#1".to_owned(), "urn:ngsi-ld:Operator:O1".to_owned()),
            ]
        );
    }

    #[test]
    fn a_temporal_repeat_earlier_in_the_source_than_the_one_written_is_written_again_and_a_later_one_is_not() {
        let (resolver, _) = latest_resolver(&[TEMPORAL]);
        let site = vec![RelationshipObject::new(
            RelationshipKey::Path(RelationshipPath::flat(name("hasSite"))),
            urn("urn:ngsi-ld:Site:9"),
        )];
        let station = station();
        let first = SourcePosition::first_of(0);

        // Each call takes the fragment's objects, so every one is handed its own copy.
        let edges_at = |record: usize| {
            resolver
                .build_edges(&station, site.clone(), EdgeRepeats::EarliestOnly, first.advanced(record))
                .len()
        };

        assert_eq!(
            [edges_at(5), edges_at(7), edges_at(2), edges_at(3), edges_at(0), edges_at(2)],
            [1, 0, 1, 0, 1, 0]
        );
        // A mapping without `observedAt` writes every repeat, and the store collapses them.
        assert_eq!(resolver.build_edges(&station, site, EdgeRepeats::Written, first.advanced(9)).len(), 1);
    }

    #[test]
    fn a_record_ranks_by_what_its_observed_at_templates_rendered_and_a_failure_is_kept_for_the_report() {
        let (resolver, mappings) = latest_resolver(&[TEMPORAL]);
        let mapping_id = MappingId::new(1);

        let plan = mappings[0].observation_plan();

        assert_eq!(resolver.record_ranking(mapping_id, plan, None), RecordRanking::Unranked);
        assert_eq!(
            resolver.record_ranking(
                mapping_id,
                plan,
                Some(RenderedObservations::new(smallvec![Ok(json!("soon"))], Vec::new(), None))
            ),
            RecordRanking::Ranked(Observations::of(
                [RecordTimestamp::Unreadable(ObservedAt::new("soon"))],
                &[],
                Vec::new(),
                TimeReading::default()
            ))
        );
        assert!(resolver.observed_at_failures.take(mapping_id).is_none());
        assert_eq!(
            resolver.record_ranking(
                mapping_id,
                plan,
                Some(RenderedObservations::new(smallvec![Err(failure("{{ ts | trim }}"))], Vec::new(), None))
            ),
            RecordRanking::Ranked(Observations::of([RecordTimestamp::Unresolvable], &[], Vec::new(), TimeReading::default()))
        );
        assert!(resolver.observed_at_failures.take(mapping_id).is_some());
    }

    #[test]
    fn resolve_batch_stores_every_fragment() {
        let (resolver, mappings) = latest_resolver(&[SIMPLE]);
        let batch = vec![
            Mapped::new(
                Fragment::builder()
                    .source_data(json!({"t": 1}))
                    .target_id(urn("urn:ngsi-ld:Station:1"))
                    .position(next_position())
                    .build(),
                Arc::clone(&mappings[0]),
            ),
            Mapped::new(
                Fragment::builder()
                    .source_data(json!({"t": 2}))
                    .target_id(urn("urn:ngsi-ld:Station:2"))
                    .position(next_position())
                    .build(),
                Arc::clone(&mappings[0]),
            ),
        ];

        let results = resolver.resolve_batch(batch);
        assert!(results.iter().all(Result::is_ok));
        assert_eq!(resolver.get_unique_entity_count().unwrap(), 2);
    }

    #[test]
    fn a_batch_sharing_one_mapping_interns_the_id_that_direct_interning_would_hand_out() {
        let (resolver, mappings) = latest_resolver(&[SIMPLE]);
        let batch: Vec<Mapped<Fragment>> = (0..16)
            .map(|index| {
                Mapped::new(
                    Fragment::builder()
                        .source_data(json!({"t": index}))
                        .target_id(urn(&format!("urn:ngsi-ld:Station:{index}")))
                        .position(next_position())
                        .build(),
                    Arc::clone(&mappings[0]),
                )
            })
            .collect();

        let results = resolver.resolve_batch(batch);

        assert!(results.iter().all(Result::is_ok));
        assert_eq!(resolver.mapping_registry.len(), 1);
        // Interning the same `Arc` again must return the id the batch already assigned it.
        let id = resolver.mapping_registry.intern(&mappings[0], &InputReading::none());
        assert_eq!(resolver.mapping_registry.len(), 1);
        assert!(Arc::ptr_eq(resolver.mapping_registry.resolve(id).unwrap().template(), &mappings[0]));
    }

    #[test]
    fn a_batch_mixing_two_mappings_stores_each_fragment_under_its_own_id() {
        let (resolver, mappings) = latest_resolver(&[SIMPLE, SECOND_MODEL]);
        let air = urn("urn:ngsi-ld:AirQualityObserved:1");
        let weather = urn("urn:ngsi-ld:WeatherObserved:1");
        let batch = vec![
            Mapped::new(
                Fragment::builder()
                    .source_data(json!({"t": 1}))
                    .target_id(air.clone())
                    .position(next_position())
                    .build(),
                Arc::clone(&mappings[0]),
            ),
            Mapped::new(
                Fragment::builder()
                    .source_data(json!({"h": 2}))
                    .target_id(weather.clone())
                    .position(next_position())
                    .build(),
                Arc::clone(&mappings[1]),
            ),
            Mapped::new(
                Fragment::builder()
                    .source_data(json!({"t": 3}))
                    .target_id(air.clone())
                    .position(next_position())
                    .build(),
                Arc::clone(&mappings[0]),
            ),
        ];

        let results = resolver.resolve_batch(batch);

        assert!(results.iter().all(Result::is_ok));
        assert_eq!(resolver.mapping_registry.len(), 2);
        let first = resolver.mapping_registry.intern(&mappings[0], &InputReading::none());
        let second = resolver.mapping_registry.intern(&mappings[1], &InputReading::none());
        assert_ne!(first, second);
        // Each id reads back through the mapping its own fragments were resolved under.
        assert!(Arc::ptr_eq(resolver.assemble(&air).unwrap().units[0].fragments()[0].template(), &mappings[0]));
        assert!(Arc::ptr_eq(
            resolver.assemble(&weather).unwrap().units[0].fragments()[0].template(),
            &mappings[1]
        ));
    }

    /// Run variables setting `network` to `value`.
    fn network(value: &str) -> InputReading {
        let mut variables = Map::new();
        variables.insert("network".to_string(), json!(value));
        InputReading::new(variables, None)
    }

    /// One fragment of the station `id`, read with `reading`, under `mapping`.
    fn station_fragment(id: &NgsiLdUri, record: serde_json::Value, reading: InputReading, mapping: &Arc<CompiledEntityTemplate>) -> Mapped<Fragment> {
        let fragment = Fragment::builder()
            .source_data(record)
            // Every fragment owns its target id, while the test keeps it to assemble the entity.
            .target_id(id.clone())
            .position(next_position())
            .reading(reading)
            .build();
        Mapped::new(fragment, Arc::clone(mapping))
    }

    #[test]
    fn inputs_sharing_a_mapping_but_not_their_variables_keep_their_records_apart() {
        let (resolver, mappings) = latest_resolver(&[SIMPLE]);
        let station = urn("urn:ngsi-ld:Station:1");
        let batch = vec![
            station_fragment(&station, json!({"t": 1}), network("bikes"), &mappings[0]),
            station_fragment(&station, json!({"t": 2}), network("scooters"), &mappings[0]),
        ];

        assert!(resolver.resolve_batch(batch).iter().all(Result::is_ok));

        let assembled = resolver.assemble(&station).unwrap();
        // Each record and its variables are copied out of the assembly to be compared in a fixed order.
        let mut variables: Vec<_> = assembled.units[0]
            .fragments()
            .iter()
            .map(|fragment| (serde_json::Value::clone(fragment.record()), fragment.reading().variables().clone()))
            .collect();
        variables.sort_by_key(|(record, _)| record.to_string());
        assert_eq!(
            variables,
            [
                (json!({"t": 1}), json!({"network": "bikes"})),
                (json!({"t": 2}), json!({"network": "scooters"})),
            ]
        );
    }

    #[test]
    fn inputs_sharing_a_mapping_and_equal_variables_merge_their_records() {
        let (resolver, mappings) = latest_resolver(&[SIMPLE]);
        let station = urn("urn:ngsi-ld:Station:1");
        let batch = vec![
            station_fragment(&station, json!({"t": 1}), network("bikes"), &mappings[0]),
            station_fragment(&station, json!({"t": 1}), network("bikes"), &mappings[0]),
        ];

        assert!(resolver.resolve_batch(batch).iter().all(Result::is_ok));

        assert_eq!(resolver.mapping_registry.len(), 1);
        assert_eq!(resolver.assemble(&station).unwrap().units[0].fragments().len(), 1);
    }

    #[test]
    fn mapping_ids_stay_stable_across_two_successive_batches() {
        let (resolver, mappings) = latest_resolver(&[SIMPLE]);
        let batch = |offset: usize| -> Vec<Mapped<Fragment>> {
            (offset..offset + 4)
                .map(|index| {
                    Mapped::new(
                        Fragment::builder()
                            .source_data(json!({"t": index}))
                            .target_id(urn(&format!("urn:ngsi-ld:Station:{index}")))
                            .position(next_position())
                            .build(),
                        Arc::clone(&mappings[0]),
                    )
                })
                .collect()
        };

        resolver.resolve_batch(batch(0));
        let first = resolver.mapping_registry.intern(&mappings[0], &InputReading::none());
        resolver.resolve_batch(batch(4));
        let second = resolver.mapping_registry.intern(&mappings[0], &InputReading::none());

        assert_eq!(first, second);
        assert_eq!(resolver.mapping_registry.len(), 1);
    }

    #[test]
    fn a_concurrent_store_batch_reports_the_time_it_spent() {
        // A dashmap run takes the concurrent path, so store-write timing must reflect the time the
        // batch actually took rather than an empty duration.
        let (resolver, mappings) = latest_resolver(&[SIMPLE]);
        let batch: Vec<Mapped<Fragment>> = (0..64)
            .map(|index| {
                Mapped::new(
                    Fragment::builder()
                        .source_data(json!({"t": index}))
                        .target_id(urn(&format!("urn:ngsi-ld:Station:{index}")))
                        .position(next_position())
                        .build(),
                    Arc::clone(&mappings[0]),
                )
            })
            .collect();

        let (results, timing) = resolver.resolve_batch_timed(batch);

        assert!(results.iter().all(Result::is_ok));
        assert!(timing.store_write() > Duration::ZERO);
    }
}
