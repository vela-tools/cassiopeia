//! The coalesced write path of [`FragmentResolver`]: a whole batch is prepared first, then flushed to
//! the relationship store and the entity store once each, which is what a transactional,
//! disk-backed store needs to stay at one round-trip per batch.

use crate::{
    entity_store::{error::EntityStoreError, observations::RecordRanking, store::FragmentWrite, write_batch::WriteBatch},
    fragment_resolver::FragmentResolver,
    mapping_id::MappingId,
    prepared_fragment::PreparedFragment,
    relationship_store::{error::RelationshipStoreError, relationship_edge::FragmentEdges},
};
use cassiopeia_common::parallelism::Parallelism;
use cassiopeia_ir::{
    fragment::Fragment,
    mapped::Mapped,
    relationship_object::RelationshipObject,
    shared_record::SharedRecord,
    source_position::SourcePosition,
};
use cassiopeia_mapping::{compiled::compiled_entity_template::CompiledEntityTemplate, template::record_bindings::RecordBindings};
use cassiopeia_ngsi_ld::entity::{ngsi_ld_uri::NgsiLdUri, scope::NgsiLdScope};
use chrono::{DateTime, Utc};
use rayon::prelude::*;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// The owned half of one entity-store write, set apart from the mapping whose read set the write
/// borrows.
struct OwnedWrite {
    base_id: NgsiLdUri,
    source_data: SharedRecord,
    bindings: RecordBindings,
    position: SourcePosition,
    mapping_id: MappingId,
    ranking: RecordRanking,
    scope: Option<NgsiLdScope>,
    expires_at: Option<DateTime<Utc>>,
    objects: Vec<RelationshipObject>,
}

impl FragmentResolver {
    /// Prepares each fragment's side-effects, interning its mapping, and returns the prepared
    /// fragments in the order of the batch with the time preparing them took.
    pub(crate) fn prepare_fragments(&self, fragments: Vec<Mapped<Fragment>>) -> (Vec<PreparedFragment>, Duration) {
        let prepare_started = Instant::now();
        let interned = self.intern_distinct(fragments.iter().map(|fragment| (fragment.template(), fragment.inner().variables())));
        let prepare = |fragment: Mapped<Fragment>| {
            let mapping_id = self.interned_id(&interned, fragment.template(), fragment.inner().variables());
            self.prepare(fragment, mapping_id)
        };

        let prepared: Vec<PreparedFragment> = match self.parallelism {
            Parallelism::Parallel => fragments.into_par_iter().map(prepare).collect(),
            Parallelism::Sequential => fragments.into_iter().map(prepare).collect(),
        };
        (prepared, prepare_started.elapsed())
    }

    /// Writes every prepared relationship edge in one batch, each beside its fragment's position,
    /// returning any failure message and the time the write took.
    pub(crate) fn write_relationship_edges(&self, prepared: &[PreparedFragment]) -> (Option<RelationshipStoreError>, Duration) {
        let batch: Vec<FragmentEdges<'_>> = prepared
            .iter()
            .filter(|prepared| !prepared.links.edges.is_empty())
            .map(|prepared| FragmentEdges {
                position: prepared.position,
                edges: &prepared.links.edges,
            })
            .collect();
        let relationship_started = Instant::now();
        let failure = if batch.is_empty() {
            None
        } else {
            self.relationship_store.add_edge_batch(&batch).err()
        };
        (failure, relationship_started.elapsed())
    }

    /// Writes every prepared fragment to the entity store as one batch, `batch`, in the order of the
    /// batch, and returns any failure message and the time the write took.
    ///
    /// Consuming the prepared fragments is what lets each record move into the store instead of being
    /// copied there. Each write borrows its mapping's read set, so the mappings are set aside first
    /// and kept alive for the whole store call. The `observedAt` failures are kept in the order of
    /// the batch, so the failure reported for a mapping is the first one in the source.
    pub(crate) fn write_entity_fragments(&self, prepared: Vec<PreparedFragment>, batch: WriteBatch) -> (Option<EntityStoreError>, Duration) {
        let (owned, mappings): (Vec<OwnedWrite>, Vec<Arc<CompiledEntityTemplate>>) = prepared
            .into_iter()
            .map(|prepared| {
                let PreparedFragment {
                    base_id,
                    source_data,
                    bindings,
                    position,
                    scope,
                    expires_at,
                    mapping,
                    mapping_id,
                    observed,
                    links,
                    ..
                } = prepared;
                (
                    OwnedWrite {
                        base_id,
                        source_data,
                        bindings,
                        position,
                        mapping_id,
                        ranking: self.record_ranking(mapping_id, mapping.observation_plan(), observed),
                        scope,
                        expires_at,
                        objects: links.kept,
                    },
                    mapping,
                )
            })
            .unzip();
        let writes: Vec<FragmentWrite<'_>> = owned
            .into_iter()
            .zip(&mappings)
            .map(|(write, mapping)| FragmentWrite {
                base_id: write.base_id,
                source_data: write.source_data,
                bindings: write.bindings,
                position: write.position,
                batch,
                mapping_id: write.mapping_id,
                ranking: write.ranking,
                scope: write.scope,
                expires_at: write.expires_at,
                reads: mapping.source_reads(),
                objects: write.objects,
            })
            .collect();
        let entity_started = Instant::now();
        let failure = if writes.is_empty() {
            None
        } else {
            self.entity_store.store_fragment_batch(writes).err()
        };
        (failure, entity_started.elapsed())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        entity_source::EntitySource,
        entity_store::redb_latest_store::RedbLatestEntityStore,
        fragment_resolver::FragmentResolver,
        relationship_store::redb_store::RedbRelationshipStore,
        test_order::next_position,
    };
    use cassiopeia_ir::{fragment::Fragment, mapped::Mapped};
    use cassiopeia_mapping::{
        source_reads::{SourceKey, SourceReads},
        template::runner::TemplateRunner,
    };
    use cassiopeia_mapping_v4::read::compile;
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{path::Path, sync::Arc};

    /// A mapping that reads nothing of a record but its `temperature`.
    const READING_TEMPERATURE: &str = r#"{
        version: "v4",
        dataModel: "Station",
        identity: { entityName: "{{ temperature }}" },
        attributes: { temperature: { source: "{{ temperature }}" } },
    }"#;

    #[test]
    fn a_coalesced_batch_merges_each_record_under_its_own_mapping_s_read_set() {
        let mut runner = TemplateRunner::new();
        let reading = Arc::clone(&compile(READING_TEMPERATURE, Path::new("test.json5"), &mut runner).unwrap().0.entities()[0]);
        assert_eq!(
            reading.source_reads(),
            &SourceReads::Keys([SourceKey::new("temperature")].into_iter().collect())
        );
        let resolver = FragmentResolver::new(
            Box::new(RedbLatestEntityStore::new().unwrap()),
            Box::new(RedbRelationshipStore::new().unwrap()),
            runner.resolver(),
        );
        let quiet: NgsiLdUri = "urn:ngsi-ld:Station:quiet".parse().unwrap();
        let loud: NgsiLdUri = "urn:ngsi-ld:Station:loud".parse().unwrap();
        let batch = [
            (&quiet, json!({"level": 2, "temperature": 20})),
            (&quiet, json!({"level": 10, "temperature": 20})),
            (&loud, json!({"level": 2, "temperature": 20})),
            (&loud, json!({"level": 2, "temperature": 21})),
        ]
        .into_iter()
        .map(|(id, record)| {
            Mapped::new(
                Fragment::builder().source_data(record).target_id(id.clone()).position(next_position()).build(),
                Arc::clone(&reading),
            )
        })
        .collect();

        let (results, _timing) = resolver.resolve_batch_timed(batch);

        assert!(results.iter().all(Result::is_ok));
        assert_eq!(resolver.assemble(&quiet).unwrap().merge, None);
        let merge = resolver.assemble(&loud).unwrap().merge;
        assert_eq!(merge.map(|merge| merge.field.to_string()), Some("temperature".to_string()));
    }
}
