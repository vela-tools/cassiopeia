use crate::{
    entity_head::{EntityHead, entity_head},
    error::ExpanderError,
    expansion_losses::ExpansionLosses,
    id_error::IdError,
    identifier::render_uri,
    relationship_objects::ObjectRendering,
};
use cassiopeia_ir::{
    entity_site::EntitySite,
    fragment::Fragment,
    mapped::Mapped,
    relationship_object::RelationshipObject,
    relationship_path::RelationshipPath,
    shared_record::SharedRecord,
    sited::Sited,
    source_position::SourcePosition,
};
use cassiopeia_mapping::{
    compiled::{compiled_entity_template::CompiledEntityTemplate, compiled_mapping::CompiledMapping},
    document::{entity_label::EntityLabel, item_binding::ItemBinding},
    each_items::each_items,
    template::{
        entity_ids::EntityIds,
        error::TemplateError,
        input_reading::InputReading,
        item_position::ItemPosition,
        produced_identifiers::ProducedIdentifiers,
        record_bindings::RecordBindings,
        resolver::TemplateResolver,
        template_input::TemplateInput,
    },
};
use cassiopeia_ngsi_ld::entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri};
use serde_json::{Map, Value as JsonValue};
use std::sync::Arc;

/// One entity an entity template identifies for a record.
struct Identified<'m> {
    /// The template producing it.
    template: &'m Arc<CompiledEntityTemplate>,
    /// The record it is rendered from in place of the source record, when its item replaces the
    /// record.
    record: Option<JsonValue>,
    /// The item it is produced for, bound as `item` beside the record, with the item's position.
    item: Option<(ItemPosition, JsonValue)>,
    /// Its identifier.
    id: NgsiLdUri,
}

impl Identified<'_> {
    /// What the entity's templates read for the record `input` reads: its own record in place of
    /// that one, when it has one, and its item, when it has one.
    fn input<'i>(&'i self, input: TemplateInput<'i>) -> TemplateInput<'i> {
        let input = self.record.as_ref().map_or(input, |record| input.with_record(record));
        self.item.as_ref().map_or(input, |(_, item)| input.with_item(item))
    }
}

/// What an entity is written under beside its identifier, or why it cannot be written.
type Head = Result<EntityHead, ExpanderError>;

/// What an entity template gives for a record, in the order of its entities, each entity with its
/// head as far as `H` has it: `Option<Head>` while the heads are being resolved, and `Head` once
/// every one is.
enum Outcome<'m, H> {
    /// An entity, identified.
    Entity(Identified<'m>, H),
    /// An entity that is not written, or a list the template could not read its entities from.
    Failed(ExpanderError),
    /// A template a mapping format v4 synthetic entity is rendered from failed: a lost link of the
    /// declaring entity when that entity is written, and a failure of its own otherwise.
    ///
    /// Exists for mapping format v4 only, and is removed with it.
    Declared {
        /// The declaring relationship.
        relationship: &'m NameBuf,
        /// The template of the declaring entity.
        entity: &'m EntityLabel,
        /// The failure.
        error: TemplateError,
    },
}

/// One entity of the record, ready to become a fragment once the record is no longer read.
struct Written<'m> {
    /// The template producing it.
    template: &'m Arc<CompiledEntityTemplate>,
    /// Its own record, or `None` when it is the source record.
    record: Option<JsonValue>,
    /// Its identifier.
    id: NgsiLdUri,
    /// What it is written under beside its identifier.
    head: EntityHead,
    /// The objects of its relationships.
    objects: Vec<RelationshipObject>,
    /// What the record binds its templates resolved after the merge to read.
    bindings: RecordBindings,
}

/// The expansion of one record by every entity template of its mapping.
pub(crate) struct RecordExpansion<'a> {
    /// The resolver every template is rendered with.
    pub(crate) resolver: &'a TemplateResolver,
    /// What the record is read with: its input's run variables and the zone its times are in.
    pub(crate) reading: &'a InputReading,
    /// The record's place in the source.
    pub(crate) position: SourcePosition,
    /// Where what the record's entities lose is recorded.
    pub(crate) losses: &'a ExpansionLosses,
}

impl RecordExpansion<'_> {
    /// Expands `data` into the entities every template of `mapping` produces, in document order,
    /// each the fragment it is written as or the failure that keeps it from being written.
    ///
    /// Every `each` and every `id` is resolved first, so the identifiers of the entities the record
    /// produces are known before any other template reads them as `ids`; then each entity's scope and
    /// `expiresAt` are resolved against them, and its relationship objects after that. A mapping
    /// format v4 template reads no `ids` but in its relationship objects, so its scope and
    /// `expiresAt` are resolved before the identifiers are gathered. The scopes and `expiresAt` of
    /// mapping format v5 are resolved until they read only the identifiers of entities that can be
    /// written (see [`resolve_heads`](Self::resolve_heads)), and those identifiers are what the
    /// relationship objects and the record bindings of every entity read, so that no entity reads
    /// or links to one that is not written, as format v4 never links to one. A failure costs only
    /// the entity it belongs to, and an unreadable `expiresAt` is recorded once its entity's head is
    /// final.
    ///
    /// Every entity read from the record holds one record, however many entities it gives: the
    /// record itself, shared, or, for the entities of an `each`, one record cut to what their
    /// template reads, shared by all of them.
    pub(crate) fn expand(&self, mapping: &CompiledMapping, data: JsonValue) -> Vec<Result<Mapped<Fragment>, ExpanderError>> {
        let data = SharedRecord::new(data);
        let input = TemplateInput::new(&data, self.reading);
        let identified: Vec<Outcome<'_, Option<Head>>> = mapping
            .entities()
            .iter()
            .flat_map(|template| self.identify(template, input))
            .map(|outcome| match outcome {
                Outcome::Entity(entity, None) if !reads_entities(entity.template) => {
                    let head = entity_head(self.resolver, entity.template, entity.input(input));
                    Outcome::Entity(entity, Some(head))
                }
                other @ (Outcome::Entity(..) | Outcome::Failed(_) | Outcome::Declared { .. }) => other,
            })
            .collect();
        let outcomes = self.resolve_heads(identified, input);
        for outcome in &outcomes {
            if let Outcome::Entity(entity, Ok(head)) = outcome {
                head.expiry.record(entity.template, &entity.id, &self.losses.expiries);
            }
        }
        let ids = written_ids(&outcomes);
        let holders = declaring_holders(&outcomes);
        // The entities of an `each` keep the record cut to what their template's own templates read,
        // cut once per template and shared by all of them, so a store that keeps the record of every
        // entity it holds, as one on disk does, keeps only that. Any other entity keeps the record it
        // shares with the record's other entities whole, which costs no copy.
        let kept = kept_records(mapping, &data);

        let mut entries: Vec<Result<Written<'_>, ExpanderError>> = Vec::with_capacity(outcomes.len());
        for outcome in outcomes {
            match outcome {
                Outcome::Entity(entity, Ok(head)) => entries.push(self.written(entity, head, input, &ids)),
                Outcome::Entity(_, Err(error)) | Outcome::Failed(error) => entries.push(Err(error)),
                Outcome::Declared { relationship, entity, error } => match holders.iter().find(|(label, _)| label == entity) {
                    // The path owns its name, which the loss keeps past the mapping it is borrowed from.
                    Some((_, holder)) => self
                        .losses
                        .links
                        .record(&Sited::new(None, RelationshipPath::flat(relationship.clone())), holder, error),
                    None => entries.push(Err(IdError::Template(error).into())),
                },
            }
        }

        entries
            .into_iter()
            .enumerate()
            .map(|(ordinal, entry)| {
                let written = entry?;
                let source_data = written.record.map_or_else(|| kept_record(&kept, written.template, &data), SharedRecord::new);
                let fragment = Fragment::builder()
                    .source_data(source_data)
                    .target_id(written.id)
                    .position(self.position.nth_fragment(ordinal))
                    .scope(written.head.scope)
                    .expires_at(written.head.expiry.instant())
                    .objects(written.objects)
                    // Every fragment of the lane shares one reading, so the clone only bumps its reference
                    // count.
                    .reading(self.reading.clone())
                    .bindings(written.bindings)
                    .build();
                Ok(Mapped::new(fragment, Arc::clone(written.template)))
            })
            .collect()
    }

    /// Resolves the head of every entity in `identified` whose template reads `ids`, against the
    /// identifiers of the entities that can be written.
    ///
    /// The first pass reads the identifiers of every entity whose head is not known to have failed.
    /// A head that fails leaves its entity out, so the heads that resolved are resolved again
    /// without it, until a pass leaves no further entity out: no scope or `expiresAt` then reads the
    /// identifier of an entity that is not written. An entity left out stays out, even when a later
    /// pass would resolve its head, since the heads of that pass read no identifier of it; so each
    /// further pass leaves out at least one more entity, and the passes end.
    fn resolve_heads<'m>(&self, identified: Vec<Outcome<'m, Option<Head>>>, input: TemplateInput<'_>) -> Vec<Outcome<'m, Head>> {
        let ids = produced_ids(identified.iter().filter_map(|outcome| match outcome {
            Outcome::Entity(entity, None | Some(Ok(_))) => Some(entity),
            Outcome::Entity(_, Some(Err(_))) | Outcome::Failed(_) | Outcome::Declared { .. } => None,
        }));
        let mut left_out = false;
        let mut outcomes: Vec<Outcome<'m, Head>> = identified
            .into_iter()
            .map(|outcome| match outcome {
                Outcome::Entity(entity, Some(head)) => Outcome::Entity(entity, head),
                Outcome::Entity(entity, None) => {
                    let head = entity_head(self.resolver, entity.template, entity.input(input).with_ids(&ids));
                    left_out |= head.is_err();
                    Outcome::Entity(entity, head)
                }
                Outcome::Failed(error) => Outcome::Failed(error),
                Outcome::Declared { relationship, entity, error } => Outcome::Declared { relationship, entity, error },
            })
            .collect();
        while left_out {
            let ids = written_ids(&outcomes);
            left_out = false;
            for outcome in &mut outcomes {
                if let Outcome::Entity(entity, head @ Ok(_)) = outcome
                    && reads_entities(entity.template)
                {
                    *head = entity_head(self.resolver, entity.template, entity.input(input).with_ids(&ids));
                    left_out |= head.is_err();
                }
            }
        }
        outcomes
    }

    /// The entities `template` identifies for the record `input` reads.
    ///
    /// A mapping format v4 synthetic entity is identified only when its gate renders, and a template
    /// with `each` identifies one entity per item.
    fn identify<'m>(&self, template: &'m Arc<CompiledEntityTemplate>, input: TemplateInput<'_>) -> Vec<Outcome<'m, Option<Head>>> {
        if let Some(gate) = template.declarer().as_ref().and_then(|declarer| declarer.gate().as_ref()) {
            match render_uri(self.resolver, gate, input) {
                Ok(Some(_)) => {}
                Ok(None) => return Vec::new(),
                Err(error) => return vec![Self::failed(template, error)],
            }
        }
        let Some(each) = template.each() else {
            return self.entity(template, input, None, None).into_iter().collect();
        };
        let items = match each_items(self.resolver, each.items(), input) {
            Ok(items) => items,
            Err(error) => {
                return vec![match each.binding() {
                    ItemBinding::PositionalRecord => Self::failed(template, IdError::Template(error)),
                    ItemBinding::Namespace => Outcome::Failed(ExpanderError::Each(error)),
                }];
            }
        };
        items
            .into_iter()
            .filter_map(|(position, item)| match each.binding() {
                ItemBinding::PositionalRecord => {
                    let record = JsonValue::Object(Map::from_iter([("0".to_owned(), item)]));
                    self.entity(template, input, Some(record), None)
                }
                ItemBinding::Namespace => self.entity(template, input, None, Some((position, item))),
            })
            .collect()
    }

    /// The one entity `template` identifies for the record `input` reads, or for `record` read in
    /// its place when it has one of its own, for `item` when it is produced for one, or nothing
    /// when a synthetic entity's identifier renders nothing.
    fn entity<'m>(
        &self,
        template: &'m Arc<CompiledEntityTemplate>,
        input: TemplateInput<'_>,
        record: Option<JsonValue>,
        item: Option<(ItemPosition, JsonValue)>,
    ) -> Option<Outcome<'m, Option<Head>>> {
        let own_input = record.as_ref().map_or(input, |record| input.with_record(record));
        let own_input = item.as_ref().map_or(own_input, |(_, item)| own_input.with_item(item));
        match render_uri(self.resolver, template.id(), own_input) {
            Ok(Some(id)) => Some(Outcome::Entity(Identified { template, record, item, id }, None)),
            Ok(None) if template.declarer().is_some() => None,
            Ok(None) => Some(Outcome::Failed(
                IdError::Absent {
                    // The error owns the type name and label past the record it was met on.
                    entity_type: template.entity_type().clone(),
                    label: template.label().clone(),
                    namespaces: template.id().namespaces(),
                }
                .into(),
            )),
            Err(error) => Some(Self::failed(template, error)),
        }
    }

    /// The outcome of `template` failing with `error`: one its declaring relationship answers for
    /// when it is a mapping format v4 synthetic entity whose template failed to render, and the
    /// failure itself otherwise.
    fn failed<H>(template: &CompiledEntityTemplate, error: IdError) -> Outcome<'_, H> {
        match (template.declarer(), error) {
            (Some(declarer), IdError::Template(error)) => Outcome::Declared {
                relationship: declarer.relationship(),
                entity: declarer.entity(),
                error,
            },
            (None, error) | (Some(_), error @ (IdError::Absent { .. } | IdError::Uri { .. } | IdError::Unminted(_))) => Outcome::Failed(error.into()),
        }
    }

    /// The entity `entity` is written as under `head`, read from its own record or else from the
    /// record `input` reads, with the objects of its relationships rendered against the identifiers
    /// `ids` of the record's entities that are written, or why it is not written.
    fn written<'m>(&self, entity: Identified<'m>, head: EntityHead, input: TemplateInput<'_>, ids: &EntityIds) -> Result<Written<'m>, ExpanderError> {
        let site = reads_entities(entity.template).then(|| {
            // The site is kept apart from the template, since a lost link or object keeps it past it.
            EntitySite::new(entity.template.label().clone(), entity.item.as_ref().map(|(position, _)| *position))
        });
        let objects = ObjectRendering {
            resolver: self.resolver,
            input: entity.input(input).with_ids(ids),
            holder: &entity.id,
            site: site.as_ref(),
            losses: self.losses,
        }
        .objects(entity.template)?;
        let Identified { template, record, item, id } = entity;
        // The item moves into what the record binds, which keeps of it only what is read after the
        // merge.
        let bindings = if reads_entities(template) {
            RecordBindings::new(template.binding_reads(), ids, item)
        } else {
            RecordBindings::none()
        };
        Ok(Written {
            template,
            record,
            id,
            head,
            objects,
            bindings,
        })
    }
}

/// The record `data` cut, for each template of `mapping` that gives one entity per item it binds as
/// `item`, to the top-level keys that template's own templates read.
fn kept_records<'m>(mapping: &'m CompiledMapping, data: &SharedRecord) -> Vec<(&'m Arc<CompiledEntityTemplate>, SharedRecord)> {
    mapping
        .entities()
        .iter()
        .filter(|template| template.each().as_ref().is_some_and(|each| each.binding() == ItemBinding::Namespace))
        .map(|template| (template, data.kept_for(template.source_reads())))
        .collect()
}

/// The record the entities of `template` keep: the one `kept` cut for it, or `data` whole.
fn kept_record(kept: &[(&Arc<CompiledEntityTemplate>, SharedRecord)], template: &Arc<CompiledEntityTemplate>, data: &SharedRecord) -> SharedRecord {
    kept.iter()
        .find(|(cut, _)| Arc::ptr_eq(cut, template))
        .map_or(data, |(_, record)| record)
        // Every entity holding the record shares it, so the clone only bumps its reference count.
        .clone()
}

/// Whether `template`'s templates read the `ids` and `item` namespaces, as every mapping format v5
/// template does.
fn reads_entities(template: &CompiledEntityTemplate) -> bool {
    template.id().namespaces().reads_entities()
}

/// The identifiers of `entities`, keyed by the label of each template: one for a template without
/// `each`, the list of its items' for one with it, in the order of the items. An entity not given is
/// left out, so the caller decides which entities a link may name: those whose head is not known to
/// have failed before the heads of mapping format v5 are resolved, and those that can be written
/// after.
fn produced_ids<'a, 'm: 'a>(entities: impl Iterator<Item = &'a Identified<'m>>) -> EntityIds {
    let mut produced: Vec<(&EntityLabel, ProducedIdentifiers<'_>)> = Vec::new();
    for entity in entities {
        let (label, id) = (entity.template.label(), &entity.id);
        if entity.template.each().is_none() {
            produced.push((label, ProducedIdentifiers::One(id)));
        } else if let Some((_, ProducedIdentifiers::Each(ids))) = produced.iter_mut().find(|(known, _)| *known == label) {
            ids.push(id);
        } else {
            produced.push((label, ProducedIdentifiers::Each(vec![id])));
        }
    }
    EntityIds::new(produced)
}

/// The identifiers of the entities in `outcomes` that can be written, those whose head resolved.
fn written_ids(outcomes: &[Outcome<'_, Head>]) -> EntityIds {
    produced_ids(outcomes.iter().filter_map(|outcome| match outcome {
        Outcome::Entity(entity, Ok(_)) => Some(entity),
        Outcome::Entity(_, Err(_)) | Outcome::Failed(_) | Outcome::Declared { .. } => None,
    }))
}

/// The identifier of each written entity whose template a failed mapping format v4 synthetic
/// entity names as its declaring entity, keyed by that template's label.
fn declaring_holders(outcomes: &[Outcome<'_, Head>]) -> Vec<(EntityLabel, NgsiLdUri)> {
    outcomes
        .iter()
        .filter_map(|outcome| match outcome {
            Outcome::Declared { entity, .. } => Some(*entity),
            Outcome::Entity(..) | Outcome::Failed(_) => None,
        })
        .filter_map(|declaring| {
            outcomes.iter().find_map(|outcome| match outcome {
                Outcome::Entity(entity, Ok(_)) if entity.template.label() == declaring && entity.template.each().is_none() => {
                    // The holder is kept past the outcomes it is found among, which become fragments.
                    Some((declaring.clone(), entity.id.clone()))
                }
                Outcome::Entity(..) | Outcome::Failed(_) | Outcome::Declared { .. } => None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::{
        error::ExpanderError,
        expander::Expander,
        expander_fixture::{Expanded, ExpanderUnderTest, edges, expander, expander_with_vars, object_urns, record, urn},
        id_error::IdError,
        scope_error::ScopeError,
    };
    use cassiopeia_ir::{fragment::Fragment, mapped::Mapped, record::Record, source_position::SourcePosition};
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};

    #[test]
    fn a_synthetic_entity_produces_a_fragment_before_the_main_one_which_links_to_it() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "Station-{{ id }}" },
                attributes: {
                    device: {
                        type: "Relationship",
                        syntheticEntity: {
                            version: "v4",
                            dataModel: "Device",
                            identity: { entityName: "Dev-{{ id }}" },
                            attributes: { name: { source: "{{ name }}" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "name": "sensor"}))).unwrap();

        // A synthetic entity comes first, then the main one, which holds the link: the synthetic
        // fragment carries none.
        assert_eq!(
            fragments.iter().map(urn).collect::<Vec<_>>(),
            ["urn:ngsi-ld:Device:Dev-1", "urn:ngsi-ld:AirQualityObserved:Station-1"]
        );
        assert_eq!(fragments[0].inner().objects(), &[]);
        assert_eq!(edges(&fragments[1]), [("device".to_string(), "urn:ngsi-ld:Device:Dev-1".to_string())]);
    }

    #[test]
    fn a_synthetic_entity_s_identifier_is_resolved_before_the_main_entity_s_links_so_the_link_names_it() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Station",
                identity: { entityName: "{{ station }}" },
                attributes: {
                    owner: {
                        type: "Relationship",
                        syntheticEntity: {
                            dataModel: "Organization",
                            identity: { entityName: "Org-{{ owner_id }}" },
                            attributes: { name: { source: "{{ owner_name }}" } },
                        },
                    },
                },
            }"#,
        );

        let entities = expander.expand_entities(record(json!({"station": "S3", "owner_id": "O2", "owner_name": "OEBB"})));

        assert_eq!(entities.urns(), ["urn:ngsi-ld:Organization:Org-O2", "urn:ngsi-ld:Station:S3"]);
        let main = entities.entity("urn:ngsi-ld:Station:S3");
        let owner = entities.entity("urn:ngsi-ld:Organization:Org-O2");
        assert_eq!(main.inner().objects().len(), 1);
        assert_eq!(main.inner().objects()[0].object(), owner.inner().target_id());
    }

    #[test]
    fn a_synthetic_entity_whose_identifier_renders_nothing_gives_no_link_and_no_recorded_loss() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Station",
                identity: { entityName: "{{ station }}" },
                attributes: {
                    owner: {
                        type: "Relationship",
                        syntheticEntity: {
                            dataModel: "Organization",
                            identity: { entityName: "{% if owner_id %}Org-{{ owner_id }}{% endif %}" },
                            attributes: { name: { source: "{{ owner_name }}" } },
                        },
                    },
                },
            }"#,
        );

        let entities = expander.expand_entities(record(json!({"station": "S3", "owner_name": "OEBB"})));

        assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S3"]);
        assert_eq!(entities.entity("urn:ngsi-ld:Station:S3").inner().objects(), &[]);
        assert!(entities.failed.is_empty(), "{:?}", entities.failed);
        assert_eq!(expander.lost_links(), []);
    }

    #[test]
    fn a_synthetic_entity_whose_identifier_fails_to_render_is_an_entity_failure_when_the_main_entity_fails_too() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Station",
                identity: { entityName: "{{ station }}" },
                attributes: {
                    owner: {
                        type: "Relationship",
                        syntheticEntity: {
                            dataModel: "Organization",
                            identity: { entityName: "{{ owner_id | upper }}" },
                            attributes: { name: { source: "{{ owner_name }}" } },
                        },
                    },
                },
            }"#,
        );

        let entities = expander.expand_entities(record(json!({"owner_name": "OEBB"})));

        assert_eq!(entities.urns(), Vec::<String>::new());
        assert!(
            matches!(
                entities.failed.as_slice(),
                [ExpanderError::Id(IdError::Template(_)), ExpanderError::Id(IdError::Absent { .. })]
            ),
            "{:?}",
            entities.failed
        );
        assert_eq!(expander.lost_links(), []);
    }

    #[test]
    fn a_synthetic_entity_whose_identifier_fails_to_render_is_a_lost_link_of_the_declaring_relationship_when_the_main_entity_is_written() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Station",
                identity: { entityName: "{{ station }}" },
                attributes: {
                    owner: {
                        type: "Relationship",
                        syntheticEntity: {
                            dataModel: "Organization",
                            identity: { entityName: "{{ owner_id | upper }}" },
                            attributes: { name: { source: "{{ owner_name }}" } },
                        },
                    },
                },
            }"#,
        );

        let entities = expander.expand_entities(record(json!({"station": "S3", "owner_name": "OEBB"})));

        assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S3"]);
        assert_eq!(entities.entity("urn:ngsi-ld:Station:S3").inner().objects(), &[]);
        assert!(entities.failed.is_empty(), "{:?}", entities.failed);
        assert_eq!(expander.lost_links(), [("owner".to_string(), "urn:ngsi-ld:Station:S3".to_string(), 1)]);
    }

    #[test]
    fn a_relationship_with_a_target_and_a_source_that_renders_nothing_produces_no_synthetic_entity() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Station",
                identity: { entityName: "{{ station }}" },
                attributes: {
                    owner: {
                        type: "Relationship",
                        source: "{{ owner_id }}",
                        target: { entity: "Organization" },
                        syntheticEntity: {
                            dataModel: "Organization",
                            identity: { entityName: "Org-{{ owner_name }}" },
                            attributes: { name: { source: "{{ owner_name }}" } },
                        },
                    },
                },
            }"#,
        );

        // The identity of the synthetic entity resolves, so only the gate, the relationship's own
        // source, tells that this record names no owner.
        let without = expander.expand_entities(record(json!({"station": "S3", "owner_name": "OEBB"})));
        let with = expander.expand_entities(record(json!({"station": "S3", "owner_id": "O2", "owner_name": "OEBB"})));

        assert_eq!(without.urns(), ["urn:ngsi-ld:Station:S3"]);
        assert_eq!(without.entity("urn:ngsi-ld:Station:S3").inner().objects(), &[]);
        assert!(without.failed.is_empty(), "{:?}", without.failed);
        assert_eq!(with.urns(), ["urn:ngsi-ld:Organization:Org-OEBB", "urn:ngsi-ld:Station:S3"]);
        assert_eq!(expander.lost_links(), []);
    }

    #[test]
    fn a_list_relationship_with_a_target_and_a_synthetic_entity_reads_each_token_as_the_first_member_of_its_own_record() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Mountain",
                identity: { entityName: "M-{{ id }}" },
                attributes: {
                    hasCountry: {
                        type: "ListRelationship",
                        source: "{{ countries }}",
                        target: { entity: "Country" },
                        syntheticEntity: {
                            dataModel: "Country",
                            identity: { entityName: "{{ this[0] }}" },
                            attributes: { name: { source: "{{ this[0] }}" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "countries": "Nepal, China"}))).unwrap();

        assert_eq!(
            fragments.iter().map(urn).collect::<Vec<_>>(),
            ["urn:ngsi-ld:Country:Nepal", "urn:ngsi-ld:Country:China", "urn:ngsi-ld:Mountain:M-1"]
        );
        assert_eq!(**fragments[0].inner().source_data(), json!({"0": "Nepal"}));
        assert_eq!(**fragments[1].inner().source_data(), json!({"0": "China"}));
        assert_eq!(**fragments[2].inner().source_data(), json!({"id": 1, "countries": "Nepal, China"}));
    }

    #[test]
    fn a_run_variable_reaches_a_per_token_synthetic_entity() {
        let mut vars = Map::new();
        vars.insert("suffix".to_string(), json!("X"));
        let expander = expander_with_vars(
            r#"{
                version: "v4",
                dataModel: "Mountain",
                identity: { entityName: "M-{{ id }}" },
                attributes: {
                    hasCountry: {
                        type: "ListRelationship",
                        source: "{{ countries }}",
                        target: { entity: "Country" },
                        syntheticEntity: {
                            dataModel: "Country",
                            identity: { entityName: "{{ this[0] }}-{{ vars.suffix }}" },
                            attributes: { name: { source: "{{ this[0] }}" } },
                        },
                    },
                },
            }"#,
            vars,
        );

        let fragments = expander.expand(record(json!({"id": 1, "countries": "Nepal, China"}))).unwrap();
        let urns: Vec<String> = fragments.iter().map(urn).collect();

        assert!(urns.contains(&"urn:ngsi-ld:Country:Nepal-X".to_string()));
        assert!(urns.contains(&"urn:ngsi-ld:Country:China-X".to_string()));
    }

    #[test]
    fn a_synthetic_entity_takes_its_own_scope_not_its_parents() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Building",
                identity: { entityName: "B-{{ id }}" },
                scope: "/Buildings",
                attributes: {
                    owner: {
                        type: "Relationship",
                        source: "{{ owner_id }}",
                        target: { entity: "Organization" },
                        syntheticEntity: {
                            dataModel: "Organization",
                            identity: { entityName: "{{ owner_id }}" },
                            scope: "/Organizations/{{ region }}",
                            attributes: { name: { source: "{{ owner_name }}" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander
            .expand(record(json!({"id": 1, "owner_id": "acme", "owner_name": "ACME", "region": "Coast"})))
            .unwrap();
        let scope_of = |target: &str| {
            let fragment = fragments.iter().find(|fragment| urn(fragment) == target).unwrap();
            serde_json::to_value(fragment.inner().scope().as_ref().unwrap()).unwrap()
        };

        assert_eq!(scope_of("urn:ngsi-ld:Building:B-1"), json!("/Buildings"));
        assert_eq!(scope_of("urn:ngsi-ld:Organization:acme"), json!("/Organizations/Coast"));
    }

    #[test]
    fn a_synthetic_entity_takes_its_own_expiry_not_its_parents() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Building",
                identity: { entityName: "B-{{ id }}" },
                expiresAt: "{{ building_until }}",
                attributes: {
                    owner: {
                        type: "Relationship",
                        source: "{{ owner_id }}",
                        target: { entity: "Organization" },
                        syntheticEntity: {
                            dataModel: "Organization",
                            identity: { entityName: "{{ owner_id }}" },
                            expiresAt: "{{ org_until }}",
                            attributes: { name: { source: "{{ owner_name }}" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander
            .expand(record(json!(
                {"id": 1, "owner_id": "acme", "owner_name": "ACME", "building_until": "2026-01-01T00:00:00Z", "org_until": "2027-01-01T00:00:00Z"}
            )))
            .unwrap();
        let expires_at_of = |target: &str| {
            let fragment = fragments.iter().find(|fragment| urn(fragment) == target).unwrap();
            fragment.inner().expires_at()
        };

        assert_eq!(
            expires_at_of("urn:ngsi-ld:Building:B-1"),
            &Some(Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap())
        );
        assert_eq!(
            expires_at_of("urn:ngsi-ld:Organization:acme"),
            &Some(Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap())
        );
    }

    #[test]
    fn a_list_relationship_with_a_synthetic_entity_materialises_one_target_per_token() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Mountain",
                identity: { entityName: "M-{{ id }}" },
                attributes: {
                    hasCountry: {
                        type: "ListRelationship",
                        source: "{{ countries }}",
                        target: { entity: "Country" },
                        syntheticEntity: {
                            dataModel: "Country",
                            identity: { entityName: "{{ this[0] }}" },
                            attributes: { name: { source: "{{ this[0] }}" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "countries": "Nepal, China"}))).unwrap();

        // The main Mountain plus one materialised Country per token.
        assert_eq!(fragments.len(), 3);
        let urns: Vec<String> = fragments.iter().map(urn).collect();
        assert!(urns.contains(&"urn:ngsi-ld:Country:Nepal".to_string()));
        assert!(urns.contains(&"urn:ngsi-ld:Country:China".to_string()));
        assert!(urns.contains(&"urn:ngsi-ld:Mountain:M-1".to_string()));

        // The main entity links to both countries through the one list relationship.
        let mountain = fragments.iter().find(|fragment| urn(fragment).contains("Mountain")).unwrap();
        assert_eq!(
            edges(mountain),
            [
                ("hasCountry".to_string(), "urn:ngsi-ld:Country:Nepal".to_string()),
                ("hasCountry".to_string(), "urn:ngsi-ld:Country:China".to_string()),
            ]
        );

        // A materialised target is emitted as an entity in its own right, linked to nothing.
        let country = fragments.iter().find(|fragment| urn(fragment).contains("Country")).unwrap();
        assert_eq!(country.inner().objects(), &[]);
    }

    /// An `AircraftModel` mapping over a headerless `planes.dat` record whose single
    /// `belongsToAircraftType` Relationship materialises its target as a synthetic `AircraftType`
    /// named by `synthetic_identity`.
    fn aircraft_expander(synthetic_identity: &str) -> ExpanderUnderTest {
        let document = r#"{
            version: "v4",
            dataModel: "AircraftModel",
            identity: { entityName: "{{ this[2] }}" },
            attributes: {
                belongsToAircraftType: {
                    source: "{% if this[1] %}{{ this[1] }}{% endif %}",
                    type: "Relationship",
                    target: { entity: "AircraftType" },
                    syntheticEntity: {
                        dataModel: "AircraftType",
                        identity: { entityName: "SYNTHETIC_IDENTITY" },
                        attributes: { codeIATA: { source: "{{ this[1] }}", type: "Property", transformation: "string" } },
                    },
                },
            },
        }"#;
        expander(&document.replace("SYNTHETIC_IDENTITY", synthetic_identity))
    }

    /// Asserts that a record whose aircraft-type code is absent yields only the main `BE58` fragment,
    /// with no synthetic fragment and no relationship object.
    fn assert_only_the_main_aircraft_model(fragments: &[Mapped<Fragment>]) {
        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:AircraftModel:BE58");
        assert_eq!(fragments[0].inner().objects(), &[]);
    }

    #[test]
    fn a_synthetic_relationship_whose_identity_reads_a_null_field_emits_no_target_and_no_link() {
        let expander = aircraft_expander("{{ this[1] }}");

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": null, "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
    }

    #[test]
    fn a_synthetic_relationship_whose_guarded_identity_renders_empty_emits_no_target_and_no_link() {
        let expander = aircraft_expander("{% if this[1] %}{{ this[1] }}{% endif %}");

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": null, "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
    }

    #[test]
    fn a_synthetic_relationship_whose_identity_reads_empty_text_emits_no_target_and_no_link() {
        let expander = aircraft_expander("{{ this[1] }}");

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": "", "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
    }

    #[test]
    fn a_synthetic_relationship_whose_composite_identity_reads_a_missing_field_emits_no_target_and_no_link() {
        // The relationship source `this[1]` is present, so only the synthetic identity's absent
        // `this[3]` can tell that this record names no aircraft type.
        let expander = aircraft_expander("Type-{{ this[3] }}");

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": "E7W", "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
    }

    #[test]
    fn a_synthetic_relationship_whose_source_is_empty_emits_no_target_even_when_its_identity_resolves() {
        // The identity's static prefix keeps it non-empty, so only the relationship source, which the
        // guard renders empty, can tell that this record names no aircraft type.
        let expander = aircraft_expander("Type-{{ this[2] }}");

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": null, "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
    }

    #[test]
    fn a_synthetic_relationship_with_a_present_code_emits_its_target_linked_from_the_main_entity() {
        let expander = aircraft_expander("{{ this[1] }}");

        let fragments = expander
            .expand(record(json!({"0": "Embraer 175 (long wing)", "1": "E7W", "2": "E75L"})))
            .unwrap();

        assert_eq!(fragments.len(), 2);
        let main = fragments.iter().find(|fragment| urn(fragment) == "urn:ngsi-ld:AircraftModel:E75L").unwrap();
        let aircraft_type = fragments.iter().find(|fragment| urn(fragment) == "urn:ngsi-ld:AircraftType:E7W").unwrap();

        // A single synthetic Relationship records its one edge on the main fragment, pointing at the
        // synthetic entity, which holds no edge of its own.
        assert_eq!(aircraft_type.inner().objects(), &[]);
        assert_eq!(edges(main), [("belongsToAircraftType".to_string(), "urn:ngsi-ld:AircraftType:E7W".to_string())]);
    }

    #[test]
    fn a_synthetic_relationship_whose_identity_fails_to_render_emits_no_target_and_no_link_and_records_the_failure() {
        let expander = aircraft_expander("{{ missing | split(pat=' ') }}");

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": "E7W", "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
        assert_eq!(
            expander.lost_links(),
            [("belongsToAircraftType".to_string(), "urn:ngsi-ld:AircraftModel:BE58".to_string(), 1)]
        );
    }

    #[test]
    fn a_synthetic_relationship_whose_source_fails_to_render_emits_no_target_and_no_link_and_records_the_failure() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AircraftModel",
                identity: { entityName: "{{ this[2] }}" },
                attributes: {
                    belongsToAircraftType: {
                        source: "{{ this[1] | lower }}",
                        type: "Relationship",
                        target: { entity: "AircraftType" },
                        syntheticEntity: {
                            dataModel: "AircraftType",
                            identity: { entityName: "Type-{{ this[2] }}" },
                            attributes: { codeIATA: { source: "{{ this[1] }}", type: "Property", transformation: "string" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": null, "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
        assert_eq!(
            expander.lost_links(),
            [("belongsToAircraftType".to_string(), "urn:ngsi-ld:AircraftModel:BE58".to_string(), 1)]
        );
    }

    /// A `Station` mapping whose `owner` Relationship materialises a synthetic `Organization`, the
    /// station named by `station_name` and declaring `station_head` beside its identity, the
    /// organization declaring `owner_head` beside its own.
    fn station_expander(station_name: &str, station_head: &str, owner_head: &str) -> ExpanderUnderTest {
        let document = r#"{
            version: "v4",
            dataModel: "Station",
            identity: { entityName: "STATION_NAME" },
            STATION_HEAD
            attributes: {
                name: { source: "{{ name }}" },
                owner: {
                    type: "Relationship",
                    syntheticEntity: {
                        dataModel: "Organization",
                        identity: { entityName: "{{ owner_id }}" },
                        OWNER_HEAD
                        attributes: { name: { source: "{{ owner_name }}" } },
                    },
                },
            },
        }"#;
        expander(
            &document
                .replace("STATION_NAME", station_name)
                .replace("STATION_HEAD", station_head)
                .replace("OWNER_HEAD", owner_head),
        )
    }

    /// A station record owned by `O2`, carrying `fields` beside the owner's.
    fn owned_station(fields: Value) -> Record {
        let Value::Object(fields) = fields else {
            panic!("the station fields must be a JSON object");
        };
        let mut data: Map<String, Value> = [("owner_id", "O2"), ("owner_name", "ÖBB"), ("owner_zone", "Wien")]
            .into_iter()
            .map(|(field, value)| (field.to_owned(), json!(value)))
            .collect();
        data.extend(fields);
        record(Value::Object(data))
    }

    /// Asserts that `entities` wrote `Organization:O2` alone, linked to nothing, and that the
    /// station's one failure is the one `is_station_failure` accepts.
    fn assert_only_the_unlinked_owner_is_written(entities: &Expanded, is_station_failure: impl Fn(&ExpanderError) -> bool) {
        assert_eq!(entities.urns(), ["urn:ngsi-ld:Organization:O2"]);
        assert_eq!(entities.entity("urn:ngsi-ld:Organization:O2").inner().objects(), &[]);
        assert!(
            matches!(entities.failed.as_slice(), [failure] if is_station_failure(failure)),
            "{:?}",
            entities.failed
        );
    }

    #[test]
    fn a_main_identity_that_resolves_to_nothing_leaves_out_the_main_entity_and_writes_the_synthetic_one_unlinked() {
        let expander = station_expander("{{ station }}", "", "");

        let entities = expander.expand_entities(owned_station(json!({"name": "Unnamed"})));

        assert_only_the_unlinked_owner_is_written(&entities, |failure| matches!(failure, ExpanderError::Id(IdError::Absent { .. })));
        assert_eq!(expander.lost_links(), []);
    }

    #[test]
    fn a_main_identity_that_fails_to_render_leaves_out_the_main_entity_and_writes_the_synthetic_one_unlinked() {
        let expander = station_expander("{{ station | upper }}", "", "");

        let entities = expander.expand_entities(owned_station(json!({"name": "Unnamed"})));

        assert_only_the_unlinked_owner_is_written(&entities, |failure| matches!(failure, ExpanderError::Id(IdError::Template(_))));
        assert_eq!(expander.lost_links(), []);
    }

    #[test]
    fn an_illegal_main_scope_leaves_out_the_main_entity_and_writes_the_synthetic_one_unlinked() {
        let expander = station_expander("{{ station }}", r#"scope: "/{{ zone }}","#, "");

        let entities = expander.expand_entities(owned_station(json!({"station": "S3", "zone": "Graz Mitte"})));

        assert_only_the_unlinked_owner_is_written(&entities, |failure| matches!(failure, ExpanderError::Scope(ScopeError::Invalid { .. })));
    }

    #[test]
    fn a_main_scope_that_fails_to_render_leaves_out_the_main_entity_and_writes_the_synthetic_one_unlinked() {
        let expander = station_expander("{{ station }}", r#"scope: "{{ zone | upper }}","#, "");

        let entities = expander.expand_entities(owned_station(json!({"station": "S3"})));

        assert_only_the_unlinked_owner_is_written(&entities, |failure| matches!(failure, ExpanderError::Scope(ScopeError::Template(_))));
    }

    #[test]
    fn a_main_expires_at_that_fails_to_render_leaves_out_the_main_entity_and_writes_the_synthetic_one_unlinked() {
        let expander = station_expander("{{ station }}", r#"expiresAt: "{{ until + 1 }}","#, "");

        let entities = expander.expand_entities(owned_station(json!({"station": "S3"})));

        assert_only_the_unlinked_owner_is_written(&entities, |failure| matches!(failure, ExpanderError::Expiry(_)));
    }

    /// Asserts that `entities` wrote `Station:S3` alone, holding no link, and that the owner's one
    /// failure is the one `is_owner_failure` accepts.
    fn assert_only_the_unlinked_station_is_written(entities: &Expanded, is_owner_failure: impl Fn(&ExpanderError) -> bool) {
        assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S3"]);
        assert_eq!(entities.entity("urn:ngsi-ld:Station:S3").inner().objects(), &[]);
        assert!(
            matches!(entities.failed.as_slice(), [failure] if is_owner_failure(failure)),
            "{:?}",
            entities.failed
        );
    }

    #[test]
    fn an_illegal_synthetic_scope_leaves_out_the_synthetic_entity_and_its_link_and_writes_the_main_one() {
        let expander = station_expander("{{ station }}", "", r#"scope: "/{{ owner_zone }}","#);

        let entities = expander.expand_entities(owned_station(json!({"station": "S3", "owner_zone": "Graz Mitte"})));

        assert_only_the_unlinked_station_is_written(&entities, |failure| matches!(failure, ExpanderError::Scope(ScopeError::Invalid { .. })));
    }

    #[test]
    fn a_synthetic_scope_that_fails_to_render_leaves_out_the_synthetic_entity_and_its_link_and_writes_the_main_one() {
        let expander = station_expander("{{ station }}", "", r#"scope: "{{ owner_region | upper }}","#);

        let entities = expander.expand_entities(owned_station(json!({"station": "S3"})));

        assert_only_the_unlinked_station_is_written(&entities, |failure| matches!(failure, ExpanderError::Scope(ScopeError::Template(_))));
    }

    #[test]
    fn a_synthetic_expires_at_that_fails_to_render_leaves_out_the_synthetic_entity_and_its_link_and_writes_the_main_one() {
        let expander = station_expander("{{ station }}", "", r#"expiresAt: "{{ owner_until + 1 }}","#);

        let entities = expander.expand_entities(owned_station(json!({"station": "S3"})));

        assert_only_the_unlinked_station_is_written(&entities, |failure| matches!(failure, ExpanderError::Expiry(_)));
    }

    #[test]
    fn a_synthetic_identity_that_resolves_to_nothing_leaves_out_the_synthetic_entity_and_its_link_without_a_failure() {
        let expander = station_expander("{{ station }}", "", "");

        let entities = expander.expand_entities(record(json!({"station": "S1", "name": "Prater"})));

        assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S1"]);
        assert_eq!(entities.entity("urn:ngsi-ld:Station:S1").inner().objects(), &[]);
        assert!(entities.failed.is_empty(), "{:?}", entities.failed);
        assert_eq!(expander.lost_links(), []);
    }

    /// A `Mountain` mapping named by `mountain_name` whose `hasCountry` `ListRelationship` materialises
    /// one `Country` per token, each scoped by its own name.
    fn mountain_expander(mountain_name: &str) -> ExpanderUnderTest {
        expander(
            &r#"{
                version: "v4",
                dataModel: "Mountain",
                identity: { entityName: "MOUNTAIN_NAME" },
                attributes: {
                    hasCountry: {
                        type: "ListRelationship",
                        source: "{{ countries }}",
                        target: { entity: "Country" },
                        syntheticEntity: {
                            dataModel: "Country",
                            identity: { entityName: "{{ this[0] }}" },
                            scope: "/{{ this[0] }}",
                            attributes: { name: { source: "{{ this[0] }}" } },
                        },
                    },
                },
            }"#
            .replace("MOUNTAIN_NAME", mountain_name),
        )
    }

    #[test]
    fn a_main_entity_that_is_not_written_still_lets_each_token_s_synthetic_entity_of_a_list_relationship_be_written() {
        let expander = mountain_expander("{{ name }}");

        let entities = expander.expand_entities(record(json!({"countries": "Nepal, China"})));

        assert_eq!(entities.urns(), ["urn:ngsi-ld:Country:Nepal", "urn:ngsi-ld:Country:China"]);
        assert!(entities.written.iter().all(|country| country.inner().objects().is_empty()));
        assert!(
            matches!(entities.failed.as_slice(), [ExpanderError::Id(IdError::Absent { .. })]),
            "{:?}",
            entities.failed
        );
    }

    #[test]
    fn a_token_whose_synthetic_entity_is_not_written_loses_only_its_own_link_of_the_list_relationship() {
        let expander = mountain_expander("M-{{ id }}");

        // A hyphen is no scope character (ETSI GS CIM 009 v1.9.1 clause 4.18), so `/Timor-Leste` is
        // no scope, while `Timor-Leste` is still an identifier.
        let entities = expander.expand_entities(record(json!({"id": 1, "countries": "Nepal, Timor-Leste"})));

        assert_eq!(entities.urns(), ["urn:ngsi-ld:Country:Nepal", "urn:ngsi-ld:Mountain:M-1"]);
        assert_eq!(object_urns(entities.entity("urn:ngsi-ld:Mountain:M-1")), ["urn:ngsi-ld:Country:Nepal"]);
        assert!(
            matches!(entities.failed.as_slice(), [ExpanderError::Scope(ScopeError::Invalid { .. })]),
            "{:?}",
            entities.failed
        );
    }

    #[test]
    fn a_failing_per_token_synthetic_identity_template_drops_that_target_and_its_link_and_records_the_failure() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Mountain",
                identity: { entityName: "M-{{ id }}" },
                attributes: {
                    hasCountry: {
                        type: "ListRelationship",
                        source: "{{ countries }}",
                        target: { entity: "Country" },
                        syntheticEntity: {
                            dataModel: "Country",
                            identity: { entityName: "{{ missing | split(pat=' ') }}" },
                            attributes: { name: { source: "{{ this[0] }}" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "countries": "Nepal China"}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:Mountain:M-1");
        assert_eq!(fragments[0].inner().objects(), &[]);
        assert_eq!(expander.lost_links(), [("hasCountry".to_string(), "urn:ngsi-ld:Mountain:M-1".to_string(), 2)]);
    }

    #[test]
    fn a_list_relationship_with_a_synthetic_entity_skips_the_target_and_link_of_an_unmintable_token() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Mountain",
                identity: { entityName: "M-{{ id }}" },
                attributes: {
                    hasCountry: {
                        type: "ListRelationship",
                        source: "{{ countries }}",
                        target: { entity: "Country" },
                        syntheticEntity: {
                            dataModel: "Country",
                            identity: { entityName: "{{ this[0] }}" },
                            attributes: { name: { source: "{{ this[0] }}" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "countries": "Nepal, •, China"}))).unwrap();

        let urns: Vec<String> = fragments.iter().map(urn).collect();
        assert_eq!(urns, ["urn:ngsi-ld:Country:Nepal", "urn:ngsi-ld:Country:China", "urn:ngsi-ld:Mountain:M-1"]);
        let mountain = fragments.iter().find(|fragment| urn(fragment) == "urn:ngsi-ld:Mountain:M-1").unwrap();
        assert_eq!(object_urns(mountain), ["urn:ngsi-ld:Country:Nepal", "urn:ngsi-ld:Country:China"]);
    }

    #[test]
    fn the_fragments_of_a_record_stand_at_the_positions_of_its_entities_in_document_order_failed_ones_included() {
        let expander = mountain_expander("M-{{ id }}");
        let first = SourcePosition::first_of(0).advanced(4);

        let entities = Expander::expand(
            &expander.expander,
            record(json!({"id": 1, "countries": "Nepal, Timor-Leste, China"})),
            first,
            &expander.losses,
        );

        // Nepal, the failed Timor-Leste, China and the main entity occupy the record's four places.
        let positions: Vec<Option<SourcePosition>> = entities
            .iter()
            .map(|entity| entity.as_ref().ok().map(|fragment| *fragment.inner().position()))
            .collect();
        assert_eq!(
            positions,
            [Some(first.nth_fragment(0)), None, Some(first.nth_fragment(2)), Some(first.nth_fragment(3))]
        );
    }
}
