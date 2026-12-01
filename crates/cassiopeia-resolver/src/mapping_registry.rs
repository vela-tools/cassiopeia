use crate::{mapping_id::MappingId, registered_mappings::RegisteredMappings};
use ahash::RandomState;
use cassiopeia_mapping::{compiled::compiled_entity_template::CompiledEntityTemplate, template::input_reading::InputReading};
use dashmap::DashMap;
use smallvec::SmallVec;
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

/// An entity template as one input renders its records through it: the template, and what the input
/// reads them with, its run variables and the zone its times are in.
///
/// Two inputs may share a mapping file and still set different variables or zones, so the same
/// template renders their records differently. A fragment's record is only ever rendered through the bound
/// template of the input it came from.
#[derive(Debug, Clone)]
pub struct BoundMapping {
    /// The entity template that renders the records.
    template: Arc<CompiledEntityTemplate>,
    /// What the records are read with.
    reading: InputReading,
}

impl BoundMapping {
    /// The entity template that renders the records.
    #[must_use]
    pub const fn template(&self) -> &Arc<CompiledEntityTemplate> {
        &self.template
    }

    /// What the records are read with.
    #[must_use]
    pub const fn reading(&self) -> &InputReading {
        &self.reading
    }
}

/// The readings one entity template has been interned with so far, each with its id. One entry in
/// the common case of a template every input reads the same way.
type MappingReadings = SmallVec<[(InputReading, MappingId); 1]>;

/// Interns each entity template, together with what an input reads its records with,
/// so each distinct pair carries a compact [`MappingId`] through the entity store instead of a
/// per-URN pointer to the full configuration.
///
/// A template is told apart by `Arc::as_ptr`: the pipeline compiles each mapping file once, holding
/// every entity template behind its own `Arc`, and clones that `Arc` onto every fragment the
/// template produces, so pointer identity is stable across calls for the lifetime of a run.
/// Readings are told apart by value, so two inputs that share a mapping and set equal variables and
/// zones, each holding its own copy, render their records alike and share an id, and their records for the
/// same entity still merge into one slot.
///
/// Repeated lookups go through a sharded map keyed by both addresses, so concurrent resolver workers
/// do not contend on a single lock. Ids are handed out from `1` upward; `MappingId(0)` stays reserved
/// as the entity store's "no fragment" sentinel.
#[derive(Debug, Default)]
pub struct MappingRegistry {
    /// Each pair of template and reading addresses seen, with its id and a handle on the reading
    /// that keeps its address from being reused while it is a key.
    by_address: DashMap<(usize, usize), (MappingId, InputReading), RandomState>,
    /// Every reading each template has been interned with, by the template's address.
    by_template: DashMap<usize, MappingReadings, RandomState>,
    /// The template and reading each id stands for.
    by_id: DashMap<u32, BoundMapping, RandomState>,
    /// The last id handed out.
    next: AtomicU32,
}

impl MappingRegistry {
    /// Creates a new, empty registry.
    #[must_use]
    pub fn new() -> MappingRegistry {
        MappingRegistry::default()
    }

    /// Returns the id for `template` read with `reading`, assigning a fresh one on first sight of a
    /// pair whose reading differs from every one the template was interned with before.
    ///
    /// Interning the same pair again, or the same template with an equal reading, returns the id
    /// already assigned to it.
    pub fn intern(&self, template: &Arc<CompiledEntityTemplate>, reading: &InputReading) -> MappingId {
        let template_address = Arc::as_ptr(template) as usize;
        let key = (template_address, reading.address());
        if let Some(known) = self.by_address.get(&key) {
            return known.0;
        }

        // The template's shard is locked while its readings are compared and an id is handed out,
        // so two workers meeting equal readings first at the same time agree on one id.
        let mut readings = self.by_template.entry(template_address).or_default();
        let known = readings.iter().find(|(known, _)| known == reading).map(|(_, id)| *id);
        let id = known.unwrap_or_else(|| {
            let id = self.allocate(template, reading);
            // The template's list keeps its own handle on the reading it compares against.
            readings.push((reading.clone(), id));
            id
        });
        // The handle keeps the reading's address from being reused for a different reading while it
        // is a key here.
        self.by_address.insert(key, (id, reading.clone()));
        id
    }

    /// Hands out the next id for `template` read with `reading`, and records what it stands for.
    fn allocate(&self, template: &Arc<CompiledEntityTemplate>, reading: &InputReading) -> MappingId {
        // `fetch_add` returns the previous value, so the first id is 1 and the `0` sentinel is never
        // handed out.
        let raw = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        // Cloning the handles only bumps reference counts; the registry keeps the template and the
        // reading alive so assembly can resolve the id back to them.
        let bound = BoundMapping {
            template: Arc::clone(template),
            reading: reading.clone(),
        };
        self.by_id.insert(raw, bound);
        MappingId::new(raw)
    }

    /// Resolves an id back to its template and reading, or `None` for the `0` sentinel or an id
    /// that was never interned.
    pub fn resolve(&self, id: MappingId) -> Option<BoundMapping> {
        let raw = id.as_u32();
        if raw == 0 {
            return None;
        }
        // The registry keeps its own handles, so the caller gets clones of them.
        self.by_id.get(&raw).map(|entry| entry.value().clone())
    }

    /// Every mapping and reading pair interned so far, by id, copied out so they can be read
    /// without the registry's locks.
    #[must_use]
    pub fn snapshot(&self) -> RegisteredMappings {
        // A snapshot owns handles on every bound template, which only bumps reference counts.
        RegisteredMappings::new(self.by_id.iter().map(|entry| (MappingId::new(*entry.key()), entry.value().clone())))
    }

    /// Returns the number of distinct mapping and reading pairs interned so far.
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// Whether nothing has been interned yet.
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use crate::{entity_store::mapping_reads::MappingReads, mapping_id::MappingId, mapping_registry::MappingRegistry};
    use cassiopeia_mapping::{
        compiled::compiled_entity_template::CompiledEntityTemplate,
        template::{input_reading::InputReading, runner::TemplateRunner},
    };
    use cassiopeia_mapping_v4::read::compile;
    use pretty_assertions::assert_eq;
    use serde_json::{Map, json};
    use std::{path::Path, sync::Arc};

    const STATION: &str = r#"{
        version: "v4",
        dataModel: "Station",
        identity: { entityName: "{{ vars.network }}-{{ id }}" },
        attributes: { name: { source: "{{ name }}" } },
    }"#;

    fn mapping() -> Arc<CompiledEntityTemplate> {
        Arc::clone(&compile(STATION, Path::new("station.json5"), &mut TemplateRunner::new()).unwrap().0.entities()[0])
    }

    /// Run variables setting `network` to `value`.
    fn network(value: &str) -> InputReading {
        let mut variables = Map::new();
        variables.insert("network".to_string(), json!(value));
        InputReading::new(variables, None)
    }

    #[test]
    fn a_snapshot_holds_every_mapping_interned_before_it_and_its_read_set() {
        let registry = MappingRegistry::new();
        let station = mapping();
        let bikes = registry.intern(&station, &network("bikes"));
        let cars = registry.intern(&station, &network("cars"));

        let snapshot = registry.snapshot();
        registry.intern(&station, &network("buses"));

        for id in [bikes, cars] {
            assert!(Arc::ptr_eq(snapshot.get(id).unwrap().template(), &station));
            assert_eq!(snapshot.reads(id), Some(station.source_reads()));
        }
        assert!(snapshot.get(MappingId::new(0)).is_none());
        assert_eq!(snapshot.reads(MappingId::new(3)), None);
    }

    #[test]
    fn the_same_mapping_read_with_the_same_variables_keeps_one_id() {
        let registry = MappingRegistry::new();
        let station = mapping();
        let variables = network("bikes");

        let first = registry.intern(&station, &variables);

        assert_eq!(registry.intern(&station, &variables), first);
        assert_eq!(registry.len(), 1);
    }

    #[test]
    fn equal_variables_held_apart_share_an_id() {
        let registry = MappingRegistry::new();
        let station = mapping();

        let first = registry.intern(&station, &network("bikes"));

        assert_eq!(registry.intern(&station, &network("bikes")), first);
        assert_eq!(
            registry.intern(&station, &InputReading::none()),
            registry.intern(&station, &InputReading::none())
        );
        assert_eq!(registry.len(), 2);
    }

    #[test]
    fn one_mapping_read_with_different_variables_gets_one_id_per_set() {
        let registry = MappingRegistry::new();
        let station = mapping();

        let bikes = registry.intern(&station, &network("bikes"));
        let scooters = registry.intern(&station, &network("scooters"));

        assert_ne!(bikes, scooters);
        assert_eq!(registry.resolve(bikes).unwrap().reading(), &network("bikes"));
        assert_eq!(registry.resolve(scooters).unwrap().reading(), &network("scooters"));
        assert!(Arc::ptr_eq(registry.resolve(scooters).unwrap().template(), &station));
    }

    #[test]
    fn distinct_mappings_get_distinct_ids_whatever_their_variables() {
        let registry = MappingRegistry::new();

        assert_ne!(
            registry.intern(&mapping(), &InputReading::none()),
            registry.intern(&mapping(), &InputReading::none())
        );
    }

    #[test]
    fn the_sentinel_and_an_unknown_id_resolve_to_nothing() {
        let registry = MappingRegistry::new();
        registry.intern(&mapping(), &InputReading::none());

        assert!(registry.resolve(MappingId::new(0)).is_none());
        assert!(registry.resolve(MappingId::new(7)).is_none());
        assert!(!registry.is_empty());
    }
}
