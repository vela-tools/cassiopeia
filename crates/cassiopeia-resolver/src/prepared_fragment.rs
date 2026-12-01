//! One fragment's store writes worked out ahead of them: the part of resolving a fragment that is the
//! same whichever write path then stores it.

use crate::{
    edge_repeats::EdgeRepeats,
    entity_store::{retention::Retention, store::FragmentWrite, write_batch::WriteBatch},
    error::Result,
    fragment_resolver::FragmentResolver,
    mapping_id::MappingId,
    relationship_store::relationship_edge::{FragmentEdges, RelationshipEdge},
};
use cassiopeia_ir::{
    fragment::{Fragment, FragmentParts},
    mapped::Mapped,
    relationship_key::RelationshipKey,
    relationship_object::RelationshipObject,
    shared_record::SharedRecord,
    source_position::SourcePosition,
};
use cassiopeia_mapping::{
    compiled::compiled_entity_template::CompiledEntityTemplate,
    rendered_observations::RenderedObservations,
    template::{record_bindings::RecordBindings, template_input::TemplateInput},
};
use cassiopeia_ngsi_ld::entity::{ngsi_ld_uri::NgsiLdUri, scope::NgsiLdScope};
use chrono::{DateTime, Utc};
use std::sync::Arc;

/// Where the objects of one fragment's relationships are stored.
pub(crate) struct FragmentLinks {
    /// The parent-child edges joined across the entity's records in the relationship store, in the
    /// order the record names their targets: those of the relationships the record does not observe
    /// (see [`observes`]).
    pub(crate) edges: Vec<RelationshipEdge>,
    /// The objects of the relationships the record observes, which the entity store keeps with the
    /// record, in the order the record names them.
    pub(crate) kept: Vec<RelationshipObject>,
}

/// Whether each record of `template` observes the relationship `key` on its own: its top-level
/// declaration has an `observedAt` of its own, so the relationship, and every relationship nested
/// beneath it, is observed at the instant each record names.
///
/// A current-state store keeps such a relationship with the record its declaration is kept from, as
/// it keeps any attribute observed several times (ETSI GS CIM 009 v1.9.1 clause 4.5.5.3), and one
/// keyed by the `datasetId` each record renders, whose objects the expander minted under the dataset
/// the record named, with the record each dataset's instance is kept from (clause 4.5.5), and a series
/// writes it at each observation's instant (clause 5.2.20), each observation with the objects its own
/// record gives. Any other relationship holds the objects joined across every record of the entity,
/// which a series writes once, as the fold keeps an attribute without `observedAt`.
fn observes(template: &CompiledEntityTemplate, key: &RelationshipKey) -> bool {
    let (name, instance) = key.top_level();
    template
        .attributes()
        .get(name)
        .and_then(|instances| instances.declarations().get(instance.map_or(0, usize::from)))
        .is_some_and(|declaration| declaration.qualifiers().observed_at().is_some())
}

/// One fragment taken apart for its store writes, with what its record is ranked by rendered and its
/// relationship edges built.
///
/// Every field is owned: the resolver is the fragment's last holder, so preparation takes the record
/// and the scope apart rather than borrowing them, and the store write moves them into place.
pub(crate) struct PreparedFragment {
    /// The entity the fragment contributes to.
    pub(crate) base_id: NgsiLdUri,
    /// The source record the fragment was expanded from.
    pub(crate) source_data: SharedRecord,
    /// What the record bound the entity's templates to read beside it.
    pub(crate) bindings: RecordBindings,
    /// Where that record stands in the run's sources.
    pub(crate) position: SourcePosition,
    /// The entity's scope, when one was resolved.
    pub(crate) scope: Option<NgsiLdScope>,
    /// The entity's `expiresAt`, when one was resolved.
    pub(crate) expires_at: Option<DateTime<Utc>>,
    /// The mapping that produced the fragment, whose read set the entity write borrows.
    pub(crate) mapping: Arc<CompiledEntityTemplate>,
    /// The interned id of the mapping read with the fragment's run variables.
    pub(crate) mapping_id: MappingId,
    /// What each of the mapping's `observedAt` templates rendered, and the instance the record names
    /// for each declaration keyed by `datasetId`, `None` when the record is not ranked. It is read as
    /// what the record ranks by only when the fragment is written, since a failure is kept against the
    /// mapping in the order the writes happen.
    pub(crate) observed: Option<RenderedObservations>,
    /// The objects of the relationships the fragment records, as edges to join or as objects to
    /// keep with the observation.
    pub(crate) links: FragmentLinks,
}

impl FragmentResolver {
    /// Takes `fragment`, produced by the mapping interned as `mapping_id`, apart for its store
    /// writes.
    pub(crate) fn prepare(&self, fragment: Mapped<Fragment>, mapping_id: MappingId) -> PreparedFragment {
        let (fragment, mapping) = fragment.into_parts();
        let temporal = mapping.is_temporal();
        // Only a store that keeps the current state ranks records, so a series run renders no
        // observation time, and names no instance, at all.
        let observed = match self.retention {
            Retention::CurrentState if temporal => Some(mapping.observe(
                &self.resolver,
                TemplateInput::new(fragment.source_data(), fragment.variables()).with_bindings(fragment.bindings()),
            )),
            Retention::CurrentState | Retention::Series => None,
        };
        // The variables were interned into the mapping id, which is what the store keeps.
        let FragmentParts {
            source_data,
            bindings,
            target_id: base_id,
            position,
            scope,
            expires_at,
            objects,
            variables: _,
        } = fragment.into_parts();
        let (kept, joined) = objects.into_iter().partition(|object| observes(&mapping, object.key()));
        let links = FragmentLinks {
            edges: self.build_edges(&base_id, joined, EdgeRepeats::of(&mapping), position),
            kept,
        };

        PreparedFragment {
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
        }
    }

    /// Writes one prepared fragment's relationship edges, at its position, then the fragment itself,
    /// with the objects of the relationships its record observes, each straight to its store, as part
    /// of `batch`.
    ///
    /// # Errors
    ///
    /// Returns [`ResolverError`](crate::error::ResolverError) when either store write fails.
    pub(crate) fn write_prepared(&self, prepared: PreparedFragment, batch: WriteBatch) -> Result<()> {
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
            links: FragmentLinks { edges, kept },
        } = prepared;
        if !edges.is_empty() {
            self.relationship_store.add_edges(FragmentEdges { position, edges: &edges })?;
        }
        let ranking = self.record_ranking(mapping_id, mapping.observation_plan(), observed);
        self.entity_store.store_fragment(FragmentWrite {
            base_id,
            source_data,
            bindings,
            position,
            batch,
            mapping_id,
            ranking,
            scope,
            expires_at,
            reads: mapping.source_reads(),
            objects: kept,
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        entity_store::{dashmap_latest_store::DashMapLatestEntityStore, dashmap_series_store::DashMapSeriesEntityStore, store::EntityStore},
        fragment_resolver::FragmentResolver,
        mapping_id::MappingId,
        relationship_store::dashmap_store::DashMapRelationshipStore,
        test_order::next_position,
    };
    use cassiopeia_ir::{fragment::Fragment, mapped::Mapped, relationship_object::RelationshipObject};
    use cassiopeia_mapping::template::runner::TemplateRunner;
    use cassiopeia_mapping_v4::read::compile;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{path::Path, slice, sync::Arc};

    const TEMPORAL: &str = r#"{
        version: "v4",
        dataModel: "Sensor",
        identity: { entityName: "{{ id }}" },
        attributes: {
            reading: { source: "{{ r }}", properties: { observedAt: { source: "{{ read_time }}" } } },
            status: { source: "{{ s }}", properties: { observedAt: { source: "{{ status_time }}" } } },
        },
    }"#;

    const STATIC: &str = r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "{{ id }}" }, attributes: { r: { source: "{{ r }}" } } }"#;

    /// How many observation times preparing one record of `document` over `store` rendered, `None`
    /// when it rendered none.
    fn rendered(store: Box<dyn EntityStore>, document: &str) -> Option<usize> {
        let mut runner = TemplateRunner::new();
        let mapping = Arc::clone(&compile(document, Path::new("sensor.json5"), &mut runner).unwrap().0.entities()[0]);
        let resolver = FragmentResolver::new(store, Box::new(DashMapRelationshipStore::new()), runner.resolver());
        let fragment = Fragment::builder()
            .source_data(json!({"id": "S1", "r": 1, "s": "ok", "read_time": "2026-03-01T11:00:00Z", "status_time": "2026-03-01T12:00:00Z"}))
            .target_id("urn:ngsi-ld:Sensor:S1".parse().unwrap())
            .position(next_position())
            .build();
        resolver
            .prepare(Mapped::new(fragment, mapping), MappingId::new(1))
            .observed
            .map(|observed| observed.times().len())
    }

    #[test]
    fn a_current_state_store_has_every_template_of_a_temporal_mapping_rendered_once() {
        assert_eq!(rendered(Box::new(DashMapLatestEntityStore::new()), TEMPORAL), Some(2));
    }

    #[test]
    fn a_series_store_has_no_observation_time_rendered() {
        assert_eq!(rendered(Box::new(DashMapSeriesEntityStore::new()), TEMPORAL), None);
    }

    #[test]
    fn a_static_mapping_has_no_observation_time_rendered() {
        assert_eq!(rendered(Box::new(DashMapLatestEntityStore::new()), STATIC), None);
    }

    /// A sensor whose site is observed at a time of its own, beside the lines serving it, which no
    /// record observes.
    const LINKED: &str = r#"{
        version: "v4",
        dataModel: "Sensor",
        identity: { entityName: "{{ id }}" },
        attributes: {
            hasSite: { type: "Relationship", target: { entity: "Site" }, source: "{{ site }}", properties: { observedAt: { source: "{{ at }}" } } },
            servedBy: { type: "ListRelationship", target: { entity: "Line" }, source: "{{ lines }}" },
        },
    }"#;

    #[test]
    fn every_store_keeps_an_observed_relationship_s_objects_with_the_record_and_joins_the_others_across_records() {
        let stores: [Box<dyn EntityStore>; 2] = [Box::new(DashMapLatestEntityStore::new()), Box::new(DashMapSeriesEntityStore::new())];
        let site = RelationshipObject::new("hasSite".parse().unwrap(), "urn:ngsi-ld:Site:9".parse().unwrap());
        let line = RelationshipObject::new("servedBy".parse().unwrap(), "urn:ngsi-ld:Line:L1".parse().unwrap());
        for store in stores {
            let mut runner = TemplateRunner::new();
            let mapping = Arc::clone(&compile(LINKED, Path::new("sensor.json5"), &mut runner).unwrap().0.entities()[0]);
            let resolver = FragmentResolver::new(store, Box::new(DashMapRelationshipStore::new()), runner.resolver());
            let fragment = Fragment::builder()
                .source_data(json!({"id": "S1", "at": "2026-03-01T11:00:00Z"}))
                .target_id("urn:ngsi-ld:Sensor:S1".parse().unwrap())
                .position(next_position())
                // Every store is handed its own copy of the record's objects.
                .objects(vec![site.clone(), line.clone()])
                .build();

            let links = resolver.prepare(Mapped::new(fragment, mapping), MappingId::new(1)).links;

            assert_eq!(links.kept, slice::from_ref(&site));
            assert_eq!(links.edges.iter().map(|edge| edge.property.as_str()).collect::<Vec<_>>(), ["servedBy"]);
        }
    }
}
