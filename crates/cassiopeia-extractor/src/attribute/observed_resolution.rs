use crate::{
    attribute::{instance_selection::InstanceSelection, resolution_context::ResolutionContext, resolution_error::Result, resolver::resolve},
    dropped_attributes::DroppedAttributes,
};
use cassiopeia_ir::{
    assembled_entity::AssembledFragment,
    attribute_content::AttributeContent,
    attribute_metadata::AttributeMetadata,
    entity_relationships::EntityRelationships,
    entity_site::EntitySite,
    instance_index::InstanceIndex,
    metadata::{EntityMetadata, MetadataStorage},
    observed_records::RecordChoice,
    resolved_attribute::ResolvedAttribute,
    resolved_instance::ResolvedInstance,
};
use cassiopeia_mapping::{
    document::{attribute_instances::AttributeInstances, template_form::Compiled},
    template::resolver::TemplateResolver,
};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use smallvec::SmallVec;
use std::{iter, mem};

/// A fragment whose entity template kept its attributes from several records, with what resolving it
/// against any of them reads.
///
/// ETSI GS CIM 009 v1.9.1 clause 4.5.5.3 resolves conflicting instances of an attribute per
/// attribute, so a current-state store kept each attribute, and each instance, from the record
/// where it was observed last, and each instance a declaration keyed by `datasetId` named from the
/// latest record naming it (clause 4.5.5). Each resolves here against that record, and an attribute
/// whose instances were kept from several records renders each record's instances against it alone.
pub(crate) struct ObservedFragment<'a> {
    /// The fragment, carrying its newest record and the records its slots kept besides.
    pub(crate) fragment: &'a AssembledFragment,
    /// The compiled-template resolver shared across the extraction stage.
    pub(crate) resolver: &'a TemplateResolver,
    /// Relationship objects already minted for the entity.
    pub(crate) relationships: &'a EntityRelationships,
    /// Where a refused conversion is recorded.
    pub(crate) dropped: &'a DroppedAttributes,
}

/// One instance a top-level attribute is written with: the declaration it resolves through, and the
/// record it resolves against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct InstanceSource {
    /// The position of the declaration among the attribute's declarations.
    declaration: usize,
    /// The record the instance was kept from.
    choice: RecordChoice,
}

impl ObservedFragment<'_> {
    /// Resolves the top-level attribute `name`, declared as `config` at `index` among its entity
    /// template's attributes, recording its metadata in `metadata`.
    ///
    /// Each declaration gives one instance, resolved against the record its slot kept, and a
    /// declaration keyed by `datasetId` one instance per `datasetId` its records named, each resolved
    /// against the record kept for it. An attribute whose declarations each give one instance from
    /// one record resolves against that record as it would against a record kept whole.
    pub(crate) fn resolve(
        &self,
        index: usize,
        name: &NameBuf,
        config: &AttributeInstances<Compiled>,
        metadata: &mut EntityMetadata,
    ) -> Result<Option<ResolvedAttribute>> {
        let sources = self.instance_sources(index, config);
        match sources.split_first() {
            Some((first, rest)) if sources.len() == config.declarations().len() && rest.iter().all(|source| source.choice == first.choice) => {
                self.resolve_on(first.choice, InstanceSelection::All, name, config, metadata)
            }
            Some(_) => self.resolve_instance_groups(&sources, name, config, metadata),
            None => Ok(None),
        }
    }

    /// The instances the top-level attribute declared as `config` at `index` is written with, in the
    /// order its declarations are declared in, each keyed declaration's in the order its instances
    /// are written.
    fn instance_sources(&self, index: usize, config: &AttributeInstances<Compiled>) -> SmallVec<[InstanceSource; 4]> {
        (0..config.declarations().len())
            .flat_map(|declaration| {
                self.fragment
                    .declaration_choices(index, declaration)
                    .into_iter()
                    .map(move |choice| InstanceSource { declaration, choice })
            })
            .collect()
    }

    /// Resolves the attribute against the record `choice` names, rendering the instances `instances`
    /// selects.
    fn resolve_on(
        &self,
        choice: RecordChoice,
        instances: InstanceSelection<'_>,
        name: &NameBuf,
        config: &AttributeInstances<Compiled>,
        metadata: &mut EntityMetadata,
    ) -> Result<Option<ResolvedAttribute>> {
        let input = self.fragment.input(choice);
        let site = EntitySite::of(self.fragment.template(), self.fragment.bindings_of(choice));
        let mut context = ResolutionContext::new(input, self.resolver, self.relationships, self.dropped, site.as_ref(), Some(metadata)).selecting(instances);
        resolve(&mut context, name, config)
    }

    /// Resolves an attribute whose instances were kept from several records: each record renders the
    /// declarations of the instances kept from it, contents and per-item metadata alike, and each
    /// instance takes its place among `sources`. A record names one instance of each declaration, so
    /// no declaration is rendered twice against one record.
    fn resolve_instance_groups(
        &self,
        sources: &[InstanceSource],
        name: &NameBuf,
        config: &AttributeInstances<Compiled>,
        metadata: &mut EntityMetadata,
    ) -> Result<Option<ResolvedAttribute>> {
        let mut contents: Vec<Option<AttributeContent>> = iter::repeat_with(|| None).take(sources.len()).collect();
        let mut per_item: Vec<AttributeMetadata> = iter::repeat_with(AttributeMetadata::default).take(sources.len()).collect();
        let mut recorded = false;
        let mut groups: SmallVec<[RecordChoice; 4]> = SmallVec::new();
        for source in sources {
            if !groups.contains(&source.choice) {
                groups.push(source.choice);
            }
        }
        for group in groups {
            let members: SmallVec<[usize; 4]> = sources
                .iter()
                .enumerate()
                .filter(|(_, source)| source.choice == group)
                .map(|(member, _)| member)
                .collect();
            let selected: SmallVec<[usize; 4]> = members
                .iter()
                .filter_map(|member| sources.get(*member))
                .map(|source| source.declaration)
                .collect();
            let member_of = |declaration: usize| {
                members
                    .iter()
                    .copied()
                    .find(|member| sources.get(*member).is_some_and(|source| source.declaration == declaration))
            };
            let selection = match config {
                AttributeInstances::Single(_) => InstanceSelection::All,
                AttributeInstances::Multiple(_) => InstanceSelection::Only(&selected),
            };
            let mut group_metadata = EntityMetadata::default();
            match self.resolve_on(group, selection, name, config, &mut group_metadata)? {
                Some(ResolvedAttribute::Instances(resolved)) => {
                    for instance in resolved {
                        let (declaration, content) = instance.into_parts();
                        if let Some(slot) = member_of(usize::from(declaration)).and_then(|member| contents.get_mut(member)) {
                            *slot = content;
                        }
                    }
                }
                // A declaration without instances, keyed by `datasetId`, gives one instance per record,
                // a relationship's holding the objects the record gave it.
                Some(ResolvedAttribute::Single(content)) => {
                    if let Some(slot) = members.first().and_then(|member| contents.get_mut(*member)) {
                        *slot = Some(content);
                    }
                }
                // The objects of a relationship none of whose declarations is keyed by `datasetId` travel
                // on the entity, so it resolves to its metadata alone.
                None => {}
            }
            match group_metadata.swap_remove(name) {
                Some(MetadataStorage::PerItem(mut items)) => {
                    recorded = true;
                    for (member, declaration) in members.iter().zip(&selected) {
                        if let (Some(item), Some(slot)) = (items.get_mut(*declaration), per_item.get_mut(*member)) {
                            *slot = mem::take(item);
                        }
                    }
                }
                Some(MetadataStorage::Shared(shared)) => {
                    recorded = true;
                    if let Some((last, others)) = members.split_last() {
                        for member in others {
                            if let Some(slot) = per_item.get_mut(*member) {
                                // Shared metadata answers for each instance of the group, so each but
                                // the last takes its own copy.
                                slot.clone_from(&shared);
                            }
                        }
                        if let Some(slot) = per_item.get_mut(*last) {
                            *slot = shared;
                        }
                    }
                }
                None => {}
            }
        }
        if recorded {
            // The map owns its key, which is only borrowed from the mapping's declaration.
            metadata.insert(name.clone(), MetadataStorage::per_item(per_item));
        }
        let instances: Vec<ResolvedInstance> = sources
            .iter()
            .zip(contents)
            .map(|(source, content)| ResolvedInstance::new(InstanceIndex::from(source.declaration), content))
            .collect();
        Ok(instances
            .iter()
            .any(|instance| instance.content().is_some())
            .then_some(ResolvedAttribute::Instances(instances)))
    }
}

#[cfg(test)]
mod tests {
    use crate::{dropped_attributes::DroppedAttributes, entity_extractor::EntityExtractor, extractor::Extractor, metadata_entries::entries};
    use cassiopeia_ir::{
        assembled_entity::{AssembledEntity, AssembledFragment, AssembledFragments},
        attribute_content::AttributeContent,
        entity::Entity,
        entity_relationships::EntityRelationships,
        instance_index::InstanceIndex,
        kept_record::KeptRecord,
        observed_records::{InstanceChoice, ObservedRecords, RecordChoice},
        relationships::{NestedRelationships, Relationships},
        resolved_attribute::ResolvedAttribute,
        resolved_instance::ResolvedInstance,
    };
    use cassiopeia_mapping::{
        compiled::compiled_mapping::CompiledMapping,
        dataset_keyed_declaration::DatasetKeyedIndex,
        template::{input_reading::InputReading, record_bindings::RecordBindings, runner::TemplateRunner},
    };
    use cassiopeia_mapping_v4::read::compile;
    use cassiopeia_mapping_v5::read;
    use cassiopeia_ngsi_ld::{entity::name::NameBuf, value::types::Value};
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use std::{path::Path, sync::Arc};

    /// Two attributes, each observed at a time of its own.
    const READING_AND_STATUS: &str = r#"{
        version: "v4",
        dataModel: "Sensor",
        identity: { entityName: "{{ code }}" },
        attributes: {
            reading: { source: "{{ reading }}", transformation: "float", properties: { observedAt: { source: "{{ read_time }}" } } },
            status: { source: "{{ status }}", properties: { observedAt: { source: "{{ status_time }}" } } },
        },
    }"#;

    /// Two instances of one forecast, each observed at a time of its own and qualified by its own
    /// provider, sharing a unit code.
    const FORECASTS: &str = r#"{
        version: "v4",
        dataModel: "WeatherForecast",
        identity: { entityName: "{{ code }}" },
        attributes: {
            temperature: {
                transformation: "float",
                properties: { unitCode: { source: "{{ unit }}" } },
                instances: [
                    {
                        source: "{{ ecmwf }}",
                        properties: {
                            datasetId: { source: "urn:ngsi-ld:Dataset:ecmwf" },
                            provider: { source: "{{ ecmwf_provider }}" },
                            observedAt: { source: "{{ ta }}" },
                        },
                    },
                    {
                        source: "{{ gfs }}",
                        properties: {
                            datasetId: { source: "urn:ngsi-ld:Dataset:gfs" },
                            provider: { source: "{{ gfs_provider }}" },
                            observedAt: { source: "{{ tb }}" },
                        },
                    },
                ],
            },
        },
    }"#;

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).unwrap()
    }

    /// Extracts the entity `newest` and `kept_for_first`, kept for the first slot of `document`,
    /// assemble into when the second slot kept `newest`.
    fn extract(document: &str, newest: JsonValue, kept_for_first: JsonValue, dropped: &DroppedAttributes) -> Entity {
        let mut runner = TemplateRunner::new();
        let (mapping, _) = compile(document, Path::new("test.json5"), &mut runner).unwrap();
        let observed = ObservedRecords::new(
            vec![KeptRecord::unbound(kept_for_first.into())],
            vec![RecordChoice::Observed(0), RecordChoice::Newest],
            Vec::new(),
        );
        extract_observed(&runner, &mapping, newest, observed, EntityRelationships::default(), dropped)
    }

    /// Extracts the entity the last entity template of `mapping`, compiled against `runner`, renders
    /// of the record `newest` and the records `observed` kept besides it, holding the relationship
    /// objects `relationships`.
    fn extract_observed(
        runner: &TemplateRunner,
        mapping: &CompiledMapping,
        newest: JsonValue,
        observed: ObservedRecords,
        relationships: EntityRelationships,
        dropped: &DroppedAttributes,
    ) -> Entity {
        let fragment = AssembledFragment::new(
            newest.into(),
            RecordBindings::none(),
            Some(Box::new(observed)),
            Arc::clone(mapping.entities().last().unwrap()),
            InputReading::none(),
        );
        let assembled = AssembledEntity::new(
            "urn:ngsi-ld:Sensor:S1".parse().unwrap(),
            None,
            None,
            relationships,
            AssembledFragments::new(fragment),
        );
        EntityExtractor::new(runner.resolver()).extract(assembled, dropped).unwrap().into_parts().0
    }

    /// The value of the single-instance attribute `attribute` of `entity`, as JSON.
    fn value(entity: &Entity, attribute: &str) -> JsonValue {
        match entity.values().as_ref().unwrap().get(&name(attribute)) {
            Some(ResolvedAttribute::Single(content)) => serde_json::to_value(content.as_value().unwrap()).unwrap(),
            other => panic!("expected one value of `{attribute}`, got {other:?}"),
        }
    }

    /// The shared qualifiers of `attribute` of `entity`.
    fn shared(entity: &Entity, attribute: &str) -> Vec<(String, JsonValue)> {
        entries(entity.metadata().as_ref().unwrap().get(&name(attribute)).unwrap().as_shared().unwrap())
    }

    #[test]
    fn each_attribute_resolves_against_the_record_its_slot_kept() {
        let newest = json!({"code": "S1", "reading": 21.5, "read_time": "2026-03-01T10:00:00Z", "status": "ok", "status_time": "2026-03-01T12:00:00Z"});
        let earlier = json!({"code": "S1", "reading": 22.5, "read_time": "2026-03-01T11:00:00Z", "status": "warm", "status_time": "2026-03-01T09:00:00Z"});

        let entity = extract(READING_AND_STATUS, newest, earlier, &DroppedAttributes::new());

        assert_eq!(value(&entity, "reading"), json!(22.5));
        assert_eq!(shared(&entity, "reading"), [("observedAt".to_string(), json!("2026-03-01T11:00:00Z"))]);
        assert_eq!(value(&entity, "status"), json!("ok"));
        assert_eq!(shared(&entity, "status"), [("observedAt".to_string(), json!("2026-03-01T12:00:00Z"))]);
    }

    #[test]
    fn each_instance_resolves_its_value_and_metadata_against_the_record_its_slot_kept() {
        let newest = json!({
            "code": "S1", "unit": "FAH", "ta": "2026-03-01T10:00:00Z", "tb": "2026-03-01T12:00:00Z",
            "ecmwf": 3.0, "ecmwf_provider": "ecmwf-newest", "gfs": 4.0, "gfs_provider": "gfs-newest",
        });
        let earlier = json!({
            "code": "S1", "unit": "CEL", "ta": "2026-03-01T11:00:00Z", "tb": "2026-03-01T09:00:00Z",
            "ecmwf": 1.0, "ecmwf_provider": "ecmwf-earlier", "gfs": 2.0, "gfs_provider": "gfs-earlier",
        });

        let entity = extract(FORECASTS, newest, earlier, &DroppedAttributes::new());

        let Some(ResolvedAttribute::Instances(instances)) = entity.values().as_ref().unwrap().get(&name("temperature")) else {
            panic!("expected the instances of `temperature`");
        };
        let instances: Vec<JsonValue> = instances
            .iter()
            .map(|instance| serde_json::to_value(instance.content().as_ref().unwrap().as_value().unwrap()).unwrap())
            .collect();
        assert_eq!(instances, [json!(1.0), json!(4.0)]);
        let items: Vec<Vec<(String, JsonValue)>> = entity
            .metadata()
            .as_ref()
            .unwrap()
            .get(&name("temperature"))
            .unwrap()
            .as_per_item()
            .unwrap()
            .iter()
            .map(entries)
            .collect();
        assert_eq!(
            items,
            [
                vec![
                    ("datasetId".to_string(), json!("urn:ngsi-ld:Dataset:ecmwf")),
                    ("observedAt".to_string(), json!("2026-03-01T11:00:00Z")),
                    ("unitCode".to_string(), json!("CEL")),
                    ("provider".to_string(), json!("ecmwf-earlier")),
                ],
                vec![
                    ("datasetId".to_string(), json!("urn:ngsi-ld:Dataset:gfs")),
                    ("observedAt".to_string(), json!("2026-03-01T12:00:00Z")),
                    ("unitCode".to_string(), json!("FAH")),
                    ("provider".to_string(), json!("gfs-newest")),
                ],
            ]
        );
    }

    #[test]
    fn an_instance_not_kept_from_a_record_is_not_read_off_it() {
        // Each record holds an unusable value only in the instance not kept from it.
        let newest = json!({"code": "S1", "ta": "2026-03-01T10:00:00Z", "tb": "2026-03-01T12:00:00Z", "ecmwf": "not a number", "gfs": 4.0});
        let earlier = json!({"code": "S1", "ta": "2026-03-01T11:00:00Z", "tb": "2026-03-01T09:00:00Z", "ecmwf": 1.0, "gfs": "not a number"});
        let dropped = DroppedAttributes::new();

        extract(FORECASTS, newest, earlier, &dropped);

        assert!(dropped.unusable_values.is_empty());
    }

    /// A forecast whose records each name the model they come from.
    const NAMED_MODELS: &str = r#"{
        version: "v5",
        entities: {
            forecast: {
                id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
                type: "WeatherForecast",
                temperature: { value: "{{ t }}", as: "number", datasetId: "urn:ngsi-ld:Dataset:{{ model }}", observedAt: "{{ time }}" },
            },
        },
    }"#;

    #[test]
    fn each_instance_of_a_declaration_keyed_by_dataset_id_resolves_against_the_record_it_was_kept_from() {
        let newest = json!({"station": "S1", "model": "gfs", "t": 22.0, "time": "2026-03-01T12:00:00Z"});
        let earlier = json!({"station": "S1", "model": "ecmwf", "t": 21.5, "time": "2026-03-01T11:00:00Z"});
        let keyed = DatasetKeyedIndex::new(0);
        let observed = ObservedRecords::new(
            vec![KeptRecord::unbound(earlier.into())],
            Vec::new(),
            vec![
                InstanceChoice::new(keyed, RecordChoice::Observed(0)),
                InstanceChoice::new(keyed, RecordChoice::Newest),
            ],
        );
        let mut runner = TemplateRunner::new();
        let (mapping, _) = read::compile(NAMED_MODELS, Path::new("test.json5"), &mut runner).unwrap();

        let entity = extract_observed(&runner, &mapping, newest, observed, EntityRelationships::default(), &DroppedAttributes::new());

        let number = |value: f64| Some(AttributeContent::Value(Value::try_from(value).unwrap()));
        assert_eq!(
            entity.values().as_ref().unwrap().get(&name("temperature")),
            Some(&ResolvedAttribute::Instances(vec![
                ResolvedInstance::new(InstanceIndex::from(0), number(21.5)),
                ResolvedInstance::new(InstanceIndex::from(0), number(22.0)),
            ]))
        );
        let items: Vec<Vec<(String, JsonValue)>> = entity
            .metadata()
            .as_ref()
            .unwrap()
            .get(&name("temperature"))
            .unwrap()
            .as_per_item()
            .unwrap()
            .iter()
            .map(entries)
            .collect();
        assert_eq!(
            items,
            [
                vec![
                    ("datasetId".to_string(), json!("urn:ngsi-ld:Dataset:ecmwf")),
                    ("observedAt".to_string(), json!("2026-03-01T11:00:00Z")),
                ],
                vec![
                    ("datasetId".to_string(), json!("urn:ngsi-ld:Dataset:gfs")),
                    ("observedAt".to_string(), json!("2026-03-01T12:00:00Z")),
                ],
            ]
        );
    }

    #[test]
    fn a_declaration_keyed_by_dataset_id_naming_one_instance_resolves_as_a_record_kept_whole() {
        let newest = json!({"station": "S1", "model": "gfs", "t": 22.0, "time": "2026-03-01T12:00:00Z"});
        let observed = ObservedRecords::new(
            vec![KeptRecord::unbound(json!({"station": "S1"}).into())],
            Vec::new(),
            vec![InstanceChoice::new(DatasetKeyedIndex::new(0), RecordChoice::Newest)],
        );
        let mut runner = TemplateRunner::new();
        let (mapping, _) = read::compile(NAMED_MODELS, Path::new("test.json5"), &mut runner).unwrap();

        let entity = extract_observed(&runner, &mapping, newest, observed, EntityRelationships::default(), &DroppedAttributes::new());

        assert_eq!(value(&entity, "temperature"), json!(22.0));
        assert_eq!(
            shared(&entity, "temperature"),
            [
                ("datasetId".to_string(), json!("urn:ngsi-ld:Dataset:gfs")),
                ("observedAt".to_string(), json!("2026-03-01T12:00:00Z")),
            ]
        );
    }

    /// A forecast whose records each name the model they come from and the device that measured it.
    const MEASURED_MODELS: &str = r#"{
        version: "v5",
        entities: {
            forecast: {
                id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
                type: "WeatherForecast",
                temperature: {
                    value: "{{ t }}",
                    as: "number",
                    datasetId: "urn:ngsi-ld:Dataset:{{ model }}",
                    observedAt: "{{ time }}",
                    measuredBy: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ device }}" },
                },
            },
        },
    }"#;

    #[test]
    fn each_instance_of_a_declaration_keyed_by_dataset_id_takes_the_relationship_nested_beneath_its_own_dataset() {
        let newest = json!({"station": "S1", "model": "gfs", "t": 22.0, "time": "2026-03-01T12:00:00Z", "device": "G"});
        let earlier = json!({"station": "S1", "model": "ecmwf", "t": 21.5, "time": "2026-03-01T11:00:00Z", "device": "E"});
        let keyed = DatasetKeyedIndex::new(0);
        let observed = ObservedRecords::new(
            vec![KeptRecord::unbound(earlier.into())],
            Vec::new(),
            vec![
                InstanceChoice::new(keyed, RecordChoice::Observed(0)),
                InstanceChoice::new(keyed, RecordChoice::Newest),
            ],
        );
        let mut nested = NestedRelationships::default();
        for (path, device) in [
            ("temperature{urn:ngsi-ld:Dataset:ecmwf}.measuredBy", "urn:ngsi-ld:Device:E"),
            ("temperature{urn:ngsi-ld:Dataset:gfs}.measuredBy", "urn:ngsi-ld:Device:G"),
        ] {
            nested.insert(path.parse().unwrap(), vec![device.parse().unwrap()]);
        }
        let relationships = EntityRelationships::new(Relationships::default(), Some(nested), None);
        let mut runner = TemplateRunner::new();
        let (mapping, _) = read::compile(MEASURED_MODELS, Path::new("test.json5"), &mut runner).unwrap();

        let entity = extract_observed(&runner, &mapping, newest, observed, relationships, &DroppedAttributes::new());

        let items: Vec<Vec<(String, JsonValue)>> = entity
            .metadata()
            .as_ref()
            .unwrap()
            .get(&name("temperature"))
            .unwrap()
            .as_per_item()
            .unwrap()
            .iter()
            .map(entries)
            .collect();
        assert_eq!(
            items,
            [
                vec![
                    ("datasetId".to_string(), json!("urn:ngsi-ld:Dataset:ecmwf")),
                    ("observedAt".to_string(), json!("2026-03-01T11:00:00Z")),
                    ("measuredBy".to_string(), json!("urn:ngsi-ld:Device:E")),
                ],
                vec![
                    ("datasetId".to_string(), json!("urn:ngsi-ld:Dataset:gfs")),
                    ("observedAt".to_string(), json!("2026-03-01T12:00:00Z")),
                    ("measuredBy".to_string(), json!("urn:ngsi-ld:Device:G")),
                ],
            ]
        );
    }

    /// A forecast whose records each name the model they come from and the devices that measured it,
    /// once as a `Relationship` and once as a `ListRelationship`.
    const LINKED_MODELS: &str = r#"{
        version: "v5",
        entities: {
            forecast: {
                id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
                type: "WeatherForecast",
                measuredBy: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ device }}", datasetId: "urn:ngsi-ld:Dataset:{{ model }}", observedAt: "{{ time }}" },
                calibratedBy: {
                    type: "ListRelationship",
                    objectList: ["urn:ngsi-ld:Device:{{ device }}"],
                    datasetId: "urn:ngsi-ld:Dataset:{{ model }}",
                    observedAt: "{{ time }}",
                },
            },
        },
    }"#;

    /// The objects of the relationships of `LINKED_MODELS` its records minted under the dataset each
    /// named: the path of the attribute in the dataset, and the object.
    fn dataset_objects(objects: &[(&str, &str)]) -> EntityRelationships {
        let mut nested = NestedRelationships::default();
        for (path, object) in objects {
            nested.insert(path.parse().unwrap(), vec![object.parse().unwrap()]);
        }
        EntityRelationships::new(Relationships::default(), Some(nested), None)
    }

    /// The earlier `ecmwf` record, the newer `gfs` one, and the two instances of `LINKED_MODELS`
    /// they were kept for.
    fn linked_records() -> (JsonValue, ObservedRecords) {
        let newest = json!({"station": "S1", "model": "gfs", "device": "G", "time": "2026-03-01T12:00:00Z"});
        let earlier = json!({"station": "S1", "model": "ecmwf", "device": "E", "time": "2026-03-01T11:00:00Z"});
        let observed = ObservedRecords::new(
            vec![KeptRecord::unbound(earlier.into())],
            Vec::new(),
            [DatasetKeyedIndex::new(0), DatasetKeyedIndex::new(1)]
                .into_iter()
                .flat_map(|keyed| {
                    [
                        InstanceChoice::new(keyed, RecordChoice::Observed(0)),
                        InstanceChoice::new(keyed, RecordChoice::Newest),
                    ]
                })
                .collect(),
        );
        (newest, observed)
    }

    fn device(name: &str) -> AttributeContent {
        AttributeContent::Value(Value::String(format!("urn:ngsi-ld:Device:{name}").into()))
    }

    fn devices(names: &[&str]) -> AttributeContent {
        AttributeContent::Value(Value::Array(
            names.iter().map(|name| Value::String(format!("urn:ngsi-ld:Device:{name}").into())).collect(),
        ))
    }

    #[test]
    fn each_instance_of_a_relationship_keyed_by_dataset_id_holds_the_objects_minted_for_its_dataset() {
        let (newest, observed) = linked_records();
        let relationships = dataset_objects(&[
            ("measuredBy{urn:ngsi-ld:Dataset:ecmwf}", "urn:ngsi-ld:Device:E"),
            ("measuredBy{urn:ngsi-ld:Dataset:gfs}", "urn:ngsi-ld:Device:G"),
            ("calibratedBy{urn:ngsi-ld:Dataset:ecmwf}", "urn:ngsi-ld:Device:E"),
            ("calibratedBy{urn:ngsi-ld:Dataset:gfs}", "urn:ngsi-ld:Device:G"),
        ]);
        let mut runner = TemplateRunner::new();
        let (mapping, _) = read::compile(LINKED_MODELS, Path::new("test.json5"), &mut runner).unwrap();

        let entity = extract_observed(&runner, &mapping, newest, observed, relationships, &DroppedAttributes::new());

        let values = entity.values().as_ref().unwrap();
        assert_eq!(
            values.get(&name("measuredBy")),
            Some(&ResolvedAttribute::Instances(vec![
                ResolvedInstance::new(InstanceIndex::from(0), Some(device("E"))),
                ResolvedInstance::new(InstanceIndex::from(0), Some(device("G"))),
            ]))
        );
        assert_eq!(
            values.get(&name("calibratedBy")),
            Some(&ResolvedAttribute::Instances(vec![
                ResolvedInstance::new(InstanceIndex::from(0), Some(devices(&["E"]))),
                ResolvedInstance::new(InstanceIndex::from(0), Some(devices(&["G"]))),
            ]))
        );
        let items: Vec<Vec<(String, JsonValue)>> = entity
            .metadata()
            .as_ref()
            .unwrap()
            .get(&name("measuredBy"))
            .unwrap()
            .as_per_item()
            .unwrap()
            .iter()
            .map(entries)
            .collect();
        assert_eq!(
            items,
            [
                vec![
                    ("datasetId".to_string(), json!("urn:ngsi-ld:Dataset:ecmwf")),
                    ("observedAt".to_string(), json!("2026-03-01T11:00:00Z")),
                ],
                vec![
                    ("datasetId".to_string(), json!("urn:ngsi-ld:Dataset:gfs")),
                    ("observedAt".to_string(), json!("2026-03-01T12:00:00Z")),
                ],
            ]
        );
    }

    #[test]
    fn an_instance_of_a_relationship_whose_record_gave_no_object_keeps_its_place_without_content() {
        let (newest, observed) = linked_records();
        let relationships = dataset_objects(&[("measuredBy{urn:ngsi-ld:Dataset:gfs}", "urn:ngsi-ld:Device:G")]);
        let mut runner = TemplateRunner::new();
        let (mapping, _) = read::compile(LINKED_MODELS, Path::new("test.json5"), &mut runner).unwrap();

        let entity = extract_observed(&runner, &mapping, newest, observed, relationships, &DroppedAttributes::new());

        let values = entity.values().as_ref().unwrap();
        assert_eq!(
            values.get(&name("measuredBy")),
            Some(&ResolvedAttribute::Instances(vec![
                ResolvedInstance::new(InstanceIndex::from(0), None),
                ResolvedInstance::new(InstanceIndex::from(0), Some(device("G"))),
            ]))
        );
        assert_eq!(values.get(&name("calibratedBy")), None);
    }

    #[test]
    fn a_relationship_keyed_by_dataset_id_naming_one_instance_resolves_as_a_record_kept_whole() {
        let newest = json!({"station": "S1", "model": "gfs", "device": "G", "time": "2026-03-01T12:00:00Z"});
        let observed = ObservedRecords::new(
            vec![KeptRecord::unbound(json!({"station": "S1"}).into())],
            Vec::new(),
            vec![InstanceChoice::new(DatasetKeyedIndex::new(0), RecordChoice::Newest)],
        );
        let relationships = dataset_objects(&[("measuredBy{urn:ngsi-ld:Dataset:gfs}", "urn:ngsi-ld:Device:G")]);
        let mut runner = TemplateRunner::new();
        let (mapping, _) = read::compile(LINKED_MODELS, Path::new("test.json5"), &mut runner).unwrap();

        let entity = extract_observed(&runner, &mapping, newest, observed, relationships, &DroppedAttributes::new());

        assert_eq!(
            entity.values().as_ref().unwrap().get(&name("measuredBy")),
            Some(&ResolvedAttribute::Single(device("G")))
        );
        assert_eq!(
            shared(&entity, "measuredBy"),
            [
                ("datasetId".to_string(), json!("urn:ngsi-ld:Dataset:gfs")),
                ("observedAt".to_string(), json!("2026-03-01T12:00:00Z")),
            ]
        );
    }

    #[test]
    fn a_relationship_whose_dataset_id_is_literal_resolves_to_its_metadata_alone_and_its_objects_travel_on_the_entity() {
        let document = r#"{
            version: "v5",
            entities: {
                forecast: {
                    id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
                    type: "WeatherForecast",
                    measuredBy: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ device }}", datasetId: "urn:ngsi-ld:Dataset:gfs", observedAt: "{{ time }}" },
                },
            },
        }"#;
        let newest = json!({"station": "S1", "device": "G", "time": "2026-03-01T12:00:00Z"});
        let observed = ObservedRecords::new(Vec::new(), Vec::new(), Vec::new());
        let mut top_level = Relationships::default();
        top_level.insert(name("measuredBy"), vec!["urn:ngsi-ld:Device:G".parse().unwrap()]);
        let relationships = EntityRelationships::new(top_level, None, None);
        let mut runner = TemplateRunner::new();
        let (mapping, _) = read::compile(document, Path::new("test.json5"), &mut runner).unwrap();

        let entity = extract_observed(&runner, &mapping, newest, observed, relationships, &DroppedAttributes::new());

        assert_eq!(entity.values().as_ref().unwrap().get(&name("measuredBy")), None);
        assert_eq!(
            entity.relationships().get(&name("measuredBy")),
            Some(&vec!["urn:ngsi-ld:Device:G".parse().unwrap()])
        );
        assert_eq!(
            shared(&entity, "measuredBy"),
            [
                ("datasetId".to_string(), json!("urn:ngsi-ld:Dataset:gfs")),
                ("observedAt".to_string(), json!("2026-03-01T12:00:00Z")),
            ]
        );
    }
}
