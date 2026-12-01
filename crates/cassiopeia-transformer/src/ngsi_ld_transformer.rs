use crate::{
    attribute_dispatch::build_attribute,
    attribute_store::AttributeStore,
    error::Result,
    instant_cache::InstantCache,
    qualifier_cache::QualifierCache,
    qualifier_losses::QualifierLosses,
    transformer::Transformer,
    unit_code_cache::UnitCodeCache,
};
use cassiopeia_common::parallelism::Parallelism;
use cassiopeia_ir::{
    attribute_owners::CarriedDeclaration,
    entity::{Entity, EntityParts},
    mapped::Mapped,
};
use cassiopeia_ngsi_ld::{entity::NgsiLdEntity, typings::Typings};
use rayon::prelude::*;
use std::sync::Arc;

/// The standard [`Transformer`]: assembles an [`NgsiLdEntity`] from an extracted entity.
#[derive(Debug, Clone, Default)]
pub struct NgsiLdTransformer {
    parallelism: Parallelism,
}

impl NgsiLdTransformer {
    /// Builds a transformer, transforming batches in parallel by default.
    #[must_use]
    pub const fn new() -> NgsiLdTransformer {
        NgsiLdTransformer {
            parallelism: Parallelism::Parallel,
        }
    }

    /// Chooses whether batches are transformed in parallel or sequentially.
    #[must_use]
    pub const fn with_parallelism(mut self, parallelism: Parallelism) -> NgsiLdTransformer {
        self.parallelism = parallelism;
        self
    }
}

/// Transforms one entity against a caller-owned unit-code cache.
///
/// Taking the cache as an argument is what lets a batch keep one per rayon worker: a `unitCode` is a
/// mapping literal drawn from a fixed set, so resolving it once per entity still paid a full
/// UN/CEFACT list match on the first attribute of every record. The result is identical either way.
fn transform_entity(mapped: Mapped<Entity>, unit_codes: &mut UnitCodeCache, losses: &QualifierLosses) -> NgsiLdEntity {
    let (entity, templates) = mapped.into_templates();
    // Nested relationships were folded into `metadata` as sub-attributes by the extractor, so the
    // transformer reads them from there and ignores the raw nested-relationship map here.
    let EntityParts {
        id,
        scope,
        expires_at,
        mut relationships,
        values,
        metadata,
        instance_relationships,
        attribute_owners,
        template_sites,
        ..
    } = entity.into_parts();
    let mut values = values.unwrap_or_default();
    // Empty in the common case: `IndexMap::default()` allocates nothing until first insert, so an
    // entity with no instance list relationships pays no allocation here.
    let mut instance_relationships = instance_relationships.unwrap_or_default();

    // Every carried template gives the same id, and entities of one id are one entity, so it is of
    // every type the templates declare, in the order they contributed, each once (ETSI GS CIM 009
    // v1.9.1 clause 4.16), and keeps the typing of each, which selects its schemas and `@context`.
    // The entity owns its types, apart from the templates declaring them.
    let mut entity_type = templates.first().entity_type().clone();
    for template in templates.iter().skip(1) {
        entity_type.join(template.entity_type());
    }
    let typings: Typings = templates.iter().map(|template| Arc::clone(template.typing())).collect();

    // One instant memo per entity: a mapping repeats the same `observedAt` and `expiresAt`
    // templates across its attributes, so each distinct text is parsed once per entity instead of
    // once per attribute. It cannot outlive the entity: an instant qualifier is record data, so a
    // longer-lived linear-scan memo would grow without bound. That is why the unit codes are
    // memoised separately and borrowed in beside it.
    let mut instants = InstantCache::new();
    let mut cache = QualifierCache::new(&mut instants, unit_codes);

    let mut store = AttributeStore {
        values: &mut values,
        relationships: &mut relationships,
        instance_relationships: &mut instance_relationships,
        metadata: metadata.as_ref(),
    };

    // A joined entity carries one template per contributing fragment, and an attribute name several
    // of them declare is built only from the declaration the extractor took it from, with that
    // declaration's value or objects. An entity one template carries records no owners and builds
    // every declaration it makes.
    let attributes = templates
        .iter()
        .enumerate()
        .flat_map(|(carried, template)| {
            template.attributes().iter().enumerate().map(move |(index, attribute)| {
                (
                    CarriedDeclaration {
                        template: carried,
                        declaration: index,
                    },
                    attribute,
                )
            })
        })
        .filter(|(at, _)| attribute_owners.as_ref().is_none_or(|owners| owners.owns(*at)))
        // The map owns its key, which is only borrowed from the mapping's declaration.
        .filter_map(|(at, (name, instances))| {
            // A loss names the attribute beneath the entity of the template that declared it.
            let site = template_sites.get(at.template).and_then(Option::as_ref);
            Some((name.clone(), build_attribute(name, instances, &mut store, &mut cache, losses.of_entity(site))?))
        })
        .collect();

    NgsiLdEntity::builder()
        .id(id)
        .entity_type(entity_type)
        .scope(scope)
        .expires_at(expires_at)
        .attributes(attributes)
        .typings(typings)
        .build()
}

impl Transformer for NgsiLdTransformer {
    fn transform(&self, mapped: Mapped<Entity>, losses: &QualifierLosses) -> Result<NgsiLdEntity> {
        Ok(transform_entity(mapped, &mut UnitCodeCache::new(), losses))
    }

    fn transform_batch(&self, entities: Vec<Mapped<Entity>>, losses: &QualifierLosses) -> Vec<Result<NgsiLdEntity>> {
        match self.parallelism {
            // `map_init` hands each rayon worker one cache for the whole batch, so a run's distinct
            // unit codes are resolved once per worker rather than once per record.
            Parallelism::Parallel => entities
                .into_par_iter()
                .map_init(UnitCodeCache::new, |unit_codes, entity| Ok(transform_entity(entity, unit_codes, losses)))
                .collect(),
            Parallelism::Sequential => {
                let mut unit_codes = UnitCodeCache::new();
                entities
                    .into_iter()
                    .map(|entity| Ok(transform_entity(entity, &mut unit_codes, losses)))
                    .collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{ngsi_ld_transformer::NgsiLdTransformer, qualifier_losses::QualifierLosses, transformer::Transformer};
    use cassiopeia_batch_sink::{batch_sink::BatchSink, recurring::Recurring};
    use cassiopeia_common::parallelism::Parallelism;
    use cassiopeia_geometry::geometry::NgsiLdGeometry;
    use cassiopeia_ir::{
        attribute_content::AttributeContent,
        attribute_metadata::AttributeMetadata,
        attribute_owners::{AttributeOwners, CarriedDeclaration},
        dataset_id_value::DatasetIdValue,
        entity::{AttributeValues, Entity},
        entity_site::EntitySite,
        instance_index::InstanceIndex,
        mapped::{EntityTemplates, Mapped},
        metadata::MetadataStorage,
        qualifier_values::QualifierValues,
        relationships::{InstanceObjects, InstanceRelationships},
        resolved_attribute::ResolvedAttribute,
        resolved_instance::ResolvedInstance,
        sited::Sited,
        sub_attribute::{SubAttribute, SubAttributeInstances, SubAttributes},
    };
    use cassiopeia_mapping::{
        compiled::compiled_entity_template::CompiledEntityTemplate,
        document::entity_label::EntityLabel,
        template::{item_position::ItemPosition, runner::TemplateRunner},
    };
    use cassiopeia_mapping_v4::read::compile;
    use cassiopeia_mapping_v5::read::compile as compile_v5;
    use cassiopeia_ngsi_ld::{
        entity::{
            NgsiLdEntity,
            attribute::{
                NgsiLdAttribute,
                NgsiLdAttributeKind,
                NgsiLdAttributeWrapper,
                language_key::LanguageKey,
                list_relationship::NgsiLdListRelationship,
                localized_text::LocalizedText,
                property::NgsiLdProperty,
                relationship::NgsiLdRelationship,
                vocab_term::VocabTerm,
            },
            attribute_path::AttributePath,
            dataset_id::DatasetId,
            entity_types::EntityTypes,
            name::NameBuf,
            ngsi_ld_uri::NgsiLdUri,
            scope::{NgsiLdScope, ScopeBuf},
            value_type::ValueType,
        },
        value::{
            json_payload::JsonPayload,
            types::{Number, Value},
        },
    };
    use cassiopeia_unreadable_timestamps::{attribute_loss::AttributeLoss, timestamp_loss::TimestampLoss};
    use cefact_units::UnitCode;
    use chrono::{DateTime, TimeZone, Utc};
    use indexmap::IndexMap;
    use pretty_assertions::{assert_eq, assert_ne};
    use serde_json::json;
    use std::{path::Path, sync::Arc};
    use vec1::vec1;

    /// The per-instance objects of one multi-attribute relationship `attribute`, by declaration index.
    fn instance_relationships(attribute: &str, instances: &[(usize, &[&str])]) -> InstanceRelationships {
        let objects: InstanceObjects = instances
            .iter()
            .map(|(index, objects)| (InstanceIndex::from(*index), objects.iter().map(|object| urn(object)).collect()))
            .collect();
        InstanceRelationships::from_iter([(name(attribute), objects)])
    }

    /// A per-instance metadata entry carrying only a `datasetId`.
    fn dataset_entry(dataset_id: &str) -> AttributeMetadata {
        qualified(
            QualifierValues::builder()
                .dataset_id(Some(DatasetIdValue::Value(qualifier(json!(dataset_id)))))
                .build(),
        )
    }

    /// Every instance's `datasetId`, in order, for a `Multi` of relationships.
    fn relationship_dataset_ids(instances: &[NgsiLdAttribute]) -> Vec<Option<&str>> {
        instances
            .iter()
            .map(|attr| {
                let NgsiLdAttribute::Relationship(relationship) = attr else {
                    panic!("expected a relationship instance, got {attr:?}");
                };
                relationship.dataset_id.as_ref().map(DatasetId::as_str)
            })
            .collect()
    }

    /// The entity template a v4 mapping `document` compiles to.
    fn mapping(document: &str) -> Arc<CompiledEntityTemplate> {
        let (compiled, _) = compile(document, Path::new("test.json5"), &mut TemplateRunner::new()).unwrap();
        Arc::clone(&compiled.entities()[0])
    }

    fn urn(value: &str) -> NgsiLdUri {
        value.parse::<NgsiLdUri>().unwrap()
    }

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).unwrap()
    }

    fn values(pairs: Vec<(&str, ResolvedAttribute)>) -> AttributeValues {
        pairs.into_iter().map(|(key, resolved)| (NameBuf::new(key).unwrap(), resolved)).collect()
    }

    /// A single-instance attribute that resolved to `value`.
    fn single(value: Value) -> ResolvedAttribute {
        ResolvedAttribute::Single(AttributeContent::Value(value))
    }

    /// A multi-instance attribute whose instances resolved to `values`, `None` for a missing one.
    fn instances(values: Vec<Option<Value>>) -> ResolvedAttribute {
        ResolvedAttribute::per_declaration(values.into_iter().map(|value| value.map(AttributeContent::Value)).collect())
    }

    /// The value a qualifier declaration read, as the extractor stores it.
    fn qualifier(value: serde_json::Value) -> Value {
        Value::try_from(value).unwrap()
    }

    /// Metadata carrying only the given `qualifiers`.
    fn qualified(qualifiers: QualifierValues) -> AttributeMetadata {
        AttributeMetadata::new(qualifiers, SubAttributes::default())
    }

    #[test]
    fn the_entity_type_comes_from_the_mapping_data_model() {
        let mapping = mapping(r#"{ version: "v4", dataModel: "dataModel.Weather/WeatherObserved", identity: { entityName: "W-{{ id }}" }, attributes: {} }"#);
        let entity = Entity::new(urn("urn:ngsi-ld:WeatherObserved:1"), json!({}), None, None, IndexMap::default(), None);

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        assert_eq!(result.entity_type.to_string(), "WeatherObserved");
    }

    #[test]
    fn the_entity_follows_the_data_models_of_the_template_naming_its_type() {
        let mapping = mapping(r#"{ version: "v4", dataModel: "dataModel.Weather/WeatherObserved", identity: { entityName: "W-{{ id }}" }, attributes: {} }"#);
        let entity = Entity::new(urn("urn:ngsi-ld:WeatherObserved:1"), json!({}), None, None, IndexMap::default(), None);

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        assert_eq!(
            result
                .typings
                .iter()
                .flat_map(|typing| typing.models().iter().map(ToString::to_string))
                .collect::<Vec<_>>(),
            ["dataModel.Weather/WeatherObserved"]
        );
    }

    /// What an entity with no attributes is written as when the templates of the v4 data models
    /// `models` each give its id, in order.
    fn joined_from(models: &[&str]) -> NgsiLdEntity {
        let templates = models
            .iter()
            .map(|model| {
                mapping(&format!(
                    r#"{{ version: "v4", dataModel: "{model}", identity: {{ entityName: "E-{{{{ id }}}}" }}, attributes: {{}} }}"#
                ))
            })
            .collect::<Vec<_>>();
        let templates = EntityTemplates::try_from_vec(templates).unwrap();
        let entity = Entity::new(urn("urn:ngsi-ld:Place:1"), json!({}), None, None, IndexMap::default(), None);
        NgsiLdTransformer::new()
            .transform(Mapped::with_templates(entity, templates), &QualifierLosses::new())
            .unwrap()
    }

    #[test]
    fn an_entity_templates_of_different_types_give_is_of_every_type_in_order_and_keeps_each_typing() {
        let result = joined_from(&[
            "dataModel.Building/Building",
            "dataModel.PointOfInterest/PointOfInterest",
            "dataModel.Building/Building",
        ]);

        assert_eq!(serde_json::to_value(&result.entity_type).unwrap(), json!(["Building", "PointOfInterest"]));
        assert_eq!(
            result
                .typings
                .iter()
                .map(|typing| typing.models().iter().map(ToString::to_string).collect::<Vec<_>>())
                .collect::<Vec<_>>(),
            [["dataModel.Building/Building"], ["dataModel.PointOfInterest/PointOfInterest"]]
        );
    }

    #[test]
    fn an_entity_templates_of_one_typing_give_keeps_that_one_typing() {
        let result = joined_from(&["dataModel.Weather/WeatherObserved", "dataModel.Weather/WeatherObserved"]);

        assert_eq!(serde_json::to_value(&result.entity_type).unwrap(), json!("WeatherObserved"));
        assert!(!result.typings.are_joined());
    }

    #[test]
    fn attributes_are_emitted_in_mapping_declaration_order() {
        // Attribute order is the mapping's declaration order, carried by the `IndexMap` the entity
        // holds; it is a property of the map type, not of whichever hasher backs it.
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: {
                zone: { source: "{{ zone }}" },
                humidity: { source: "{{ humidity }}" },
                airTemperature: { source: "{{ air }}" },
            } }"#,
        );
        let mut entity = Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), None, None, IndexMap::default(), None);
        entity.set_values(Some(values(vec![
            ("zone", single(Value::String("north".into()))),
            ("humidity", single(Value::Number(Number::Integer(51)))),
            ("airTemperature", single(Value::Number(Number::Integer(19)))),
        ])));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        assert_eq!(
            result.attributes.keys().map(NameBuf::as_str).collect::<Vec<&str>>(),
            ["zone", "humidity", "airTemperature"]
        );
    }

    #[test]
    fn a_property_carries_its_resolved_value() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { temperature: { source: "{{ t }}", transformation: "float" } } }"#,
        );
        let value_map = values(vec![("temperature", single(Value::try_from(25.5).unwrap()))]);
        let entity = Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), None, None, IndexMap::default(), Some(value_map));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Single(attr)) = result.attributes.get(&name("temperature")) else {
            panic!("expected a single property");
        };
        let NgsiLdAttribute::Property(property) = attr.as_ref() else {
            panic!("expected a property");
        };
        assert_eq!(property.value, Value::try_from(25.5).unwrap());
    }

    #[test]
    fn a_declared_value_type_is_carried_onto_the_property() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Place", identity: { entityName: "P-{{ id }}" }, attributes: { address: { source: "{{ a }}", valueType: "PostalAddress" } } }"#,
        );
        let value_map = values(vec![("address", single(Value::String("Pariser Platz".into())))]);
        let entity = Entity::new(urn("urn:ngsi-ld:Place:1"), json!({}), None, None, IndexMap::default(), Some(value_map));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Single(attr)) = result.attributes.get(&name("address")) else {
            panic!("expected a single property");
        };
        let NgsiLdAttribute::Property(property) = attr.as_ref() else {
            panic!("expected a property");
        };
        assert_eq!(property.value_type.as_ref().map(ValueType::as_str), Some("PostalAddress"));
    }

    #[test]
    fn each_instance_carries_its_own_value_type_or_else_the_attribute_one() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Place", identity: { entityName: "P-{{ id }}" }, attributes: {
                address: {
                    valueType: "String",
                    instances: [
                        { source: "{{ text }}" },
                        { source: "{{ structured }}", valueType: "PostalAddress" },
                    ],
                },
            } }"#,
        );
        let value_map = values(vec![(
            "address",
            instances(vec![
                Some(Value::String("Pariser Platz".into())),
                Some(Value::String("Unter den Linden".into())),
            ]),
        )]);
        let entity = Entity::new(urn("urn:ngsi-ld:Place:1"), json!({}), None, None, IndexMap::default(), Some(value_map));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("address")) else {
            panic!("expected a multi-instance attribute");
        };
        let value_types: Vec<Option<&str>> = instances
            .iter()
            .map(|attr| {
                let NgsiLdAttribute::Property(property) = attr else {
                    panic!("expected a property instance, got {attr:?}");
                };
                property.value_type.as_ref().map(ValueType::as_str)
            })
            .collect();
        assert_eq!(value_types, [Some("String"), Some("PostalAddress")]);
    }

    /// The value type and `datasetId` of each property instance of `attribute` in `result`, which
    /// must be written as several instances.
    fn instance_types_and_datasets(result: &NgsiLdEntity, attribute: &str) -> Vec<(Option<String>, Option<String>)> {
        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name(attribute)) else {
            panic!("expected a multi-instance attribute");
        };
        instances
            .iter()
            .map(|attr| {
                let NgsiLdAttribute::Property(property) = attr else {
                    panic!("expected a property instance, got {attr:?}");
                };
                (
                    property.value_type.as_ref().map(|value_type| value_type.as_str().to_owned()),
                    property.dataset_id.as_ref().map(|dataset_id| dataset_id.as_str().to_owned()),
                )
            })
            .collect()
    }

    /// A string instance resolved through the declaration at `declaration`.
    fn text_instance(declaration: usize, text: &str) -> ResolvedInstance {
        ResolvedInstance::new(InstanceIndex::from(declaration), Some(AttributeContent::Value(Value::String(text.into()))))
    }

    #[test]
    fn a_single_declaration_resolved_to_several_instances_writes_each_with_the_declaration_s_value_type() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Place", identity: { entityName: "P-{{ id }}" }, attributes: { address: { source: "{{ a }}", valueType: "PostalAddress" } } }"#,
        );
        let value_map = values(vec![(
            "address",
            ResolvedAttribute::Instances(vec![text_instance(0, "Pariser Platz"), text_instance(0, "Unter den Linden")]),
        )]);
        let mut metadata = IndexMap::default();
        metadata.insert(
            name("address"),
            MetadataStorage::per_item(vec![dataset_entry("urn:ngsi-ld:dataset:a"), dataset_entry("urn:ngsi-ld:dataset:b")]),
        );
        let mut entity = Entity::new(urn("urn:ngsi-ld:Place:1"), json!({}), None, None, IndexMap::default(), Some(value_map));
        entity.set_metadata(Some(metadata));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let postal = Some("PostalAddress".to_owned());
        assert_eq!(
            instance_types_and_datasets(&result, "address"),
            [
                (postal.clone(), Some("urn:ngsi-ld:dataset:a".to_owned())),
                (postal, Some("urn:ngsi-ld:dataset:b".to_owned())),
            ]
        );
    }

    #[test]
    fn instances_resolved_through_one_declaration_each_carry_that_declaration_s_value_type() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Place", identity: { entityName: "P-{{ id }}" }, attributes: {
                address: {
                    valueType: "String",
                    instances: [
                        { source: "{{ text }}" },
                        { source: "{{ structured }}", valueType: "PostalAddress" },
                    ],
                },
            } }"#,
        );
        let value_map = values(vec![(
            "address",
            ResolvedAttribute::Instances(vec![text_instance(1, "a"), text_instance(0, "b"), text_instance(1, "c")]),
        )]);
        let entity = Entity::new(urn("urn:ngsi-ld:Place:1"), json!({}), None, None, IndexMap::default(), Some(value_map));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let value_types: Vec<Option<String>> = instance_types_and_datasets(&result, "address")
            .into_iter()
            .map(|(value_type, _)| value_type)
            .collect();
        assert_eq!(
            value_types,
            [Some("PostalAddress".to_owned()), Some("String".to_owned()), Some("PostalAddress".to_owned())]
        );
    }

    /// Transforms `entity`, carried by `templates` in their order, after recording that the declaration
    /// at `owner` owns the attribute it names.
    fn transform_joined(mut entity: Entity, templates: EntityTemplates, owner: CarriedDeclaration) -> NgsiLdEntity {
        let mut owners = AttributeOwners::new(&templates);
        owners.claim(owner);
        entity.set_attribute_owners(Some(owners));
        NgsiLdTransformer::new()
            .transform(Mapped::with_templates(entity, templates), &QualifierLosses::new())
            .unwrap()
    }

    #[test]
    fn a_shared_name_is_built_with_the_declaration_of_the_mapping_that_owns_it() {
        // The first mapping declares a raw-JSON attribute, which would find no JSON in the text the
        // second mapping resolved and drop it.
        let first = mapping(
            r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { label: { type: "JsonProperty", source: "{{ label }}" } } }"#,
        );
        let second =
            mapping(r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { label: { source: "{{ label }}" } } }"#);
        let value_map = values(vec![("label", single(Value::String("North".into())))]);
        let entity = Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), None, None, IndexMap::default(), Some(value_map));

        let result = transform_joined(
            entity,
            EntityTemplates::try_from_vec(vec![first, second]).unwrap(),
            CarriedDeclaration { template: 1, declaration: 0 },
        );

        let Some(NgsiLdAttributeWrapper::Single(attr)) = result.attributes.get(&name("label")) else {
            panic!("expected a single attribute");
        };
        let NgsiLdAttribute::Property(property) = attr.as_ref() else {
            panic!("expected a property, got {attr:?}");
        };
        assert_eq!(property.value, Value::String("North".into()));
    }

    #[test]
    fn a_later_mapping_s_declaration_of_a_name_an_earlier_mapping_owns_is_never_built() {
        let first =
            mapping(r#"{ version: "v4", dataModel: "Device", identity: { entityName: "D-{{ id }}" }, attributes: { owner: { source: "{{ owner }}" } } }"#);
        let second = mapping(
            r#"{ version: "v4", dataModel: "Device", identity: { entityName: "D-{{ id }}" }, attributes: { owner: { type: "Relationship", source: "{{ owner }}", target: { entity: "Person" } } } }"#,
        );
        let mut relationships = IndexMap::default();
        relationships.insert(name("owner"), vec![urn("urn:ngsi-ld:Person:7")]);
        let value_map = values(vec![("owner", single(Value::String("Ada".into())))]);
        let entity = Entity::new(urn("urn:ngsi-ld:Device:1"), json!({}), None, None, relationships, Some(value_map));

        let result = transform_joined(
            entity,
            EntityTemplates::try_from_vec(vec![first, second]).unwrap(),
            CarriedDeclaration { template: 0, declaration: 0 },
        );

        let Some(NgsiLdAttributeWrapper::Single(attr)) = result.attributes.get(&name("owner")) else {
            panic!("expected a single attribute");
        };
        let NgsiLdAttribute::Property(property) = attr.as_ref() else {
            panic!("expected the first mapping's property, got {attr:?}");
        };
        assert_eq!(property.value, Value::String("Ada".into()));
    }

    #[test]
    fn a_value_without_a_declaration_is_dropped() {
        let mapping = mapping(r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: {} }"#);
        let value_map = values(vec![("stray", single(Value::String("x".into())))]);
        let entity = Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), None, None, IndexMap::default(), Some(value_map));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        assert!(result.attributes.is_empty());
    }

    #[test]
    fn a_relationship_points_at_its_object_and_carries_the_object_type() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Device", identity: { entityName: "D-{{ id }}" }, attributes: { controlledAsset: { type: "Relationship", source: "{{ asset }}", target: { entity: "Building" } } } }"#,
        );
        let mut relationships = IndexMap::default();
        relationships.insert(name("controlledAsset"), vec![urn("urn:ngsi-ld:Building:9")]);
        let entity = Entity::new(urn("urn:ngsi-ld:Device:1"), json!({}), None, None, relationships, None);

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Single(attr)) = result.attributes.get(&name("controlledAsset")) else {
            panic!("expected a single relationship");
        };
        let NgsiLdAttribute::Relationship(relationship) = attr.as_ref() else {
            panic!("expected a relationship");
        };
        assert_eq!(relationship.object, vec1![urn("urn:ngsi-ld:Building:9")]);
        assert_eq!(relationship.object_type, Some(EntityTypes::from(name("Building"))));
    }

    #[test]
    fn a_list_relationship_collects_every_object() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Device", identity: { entityName: "D-{{ id }}" }, attributes: { assets: { type: "ListRelationship", source: "{{ assets }}", target: { entity: "Building" } } } }"#,
        );
        let mut relationships = IndexMap::default();
        relationships.insert(name("assets"), vec![urn("urn:ngsi-ld:Building:1"), urn("urn:ngsi-ld:Building:2")]);
        let entity = Entity::new(urn("urn:ngsi-ld:Device:1"), json!({}), None, None, relationships, None);

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Single(attr)) = result.attributes.get(&name("assets")) else {
            panic!("expected a single list relationship");
        };
        let NgsiLdAttribute::ListRelationship(relationship) = attr.as_ref() else {
            panic!("expected a list relationship");
        };
        assert_eq!(relationship.object_list.len(), 2);
        assert_eq!(relationship.object_type, Some(EntityTypes::from(name("Building"))));
    }

    #[test]
    fn a_shared_observed_at_qualifier_lands_on_the_property() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { temperature: { source: "{{ t }}", transformation: "float", properties: { observedAt: { source: "{{ ts }}" } } } } }"#,
        );
        let value_map = values(vec![("temperature", single(Value::try_from(20.0).unwrap()))]);
        let mut metadata = IndexMap::default();
        let shared = qualified(QualifierValues::builder().observed_at(Some(qualifier(json!("2026-04-03T22:00:20Z")))).build());
        metadata.insert(name("temperature"), MetadataStorage::shared(shared));
        let mut entity = Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), None, None, IndexMap::default(), Some(value_map));
        entity.set_metadata(Some(metadata));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Single(attr)) = result.attributes.get(&name("temperature")) else {
            panic!("expected a single property");
        };
        let NgsiLdAttribute::Property(property) = attr.as_ref() else {
            panic!("expected a property");
        };
        assert!(property.observed_at.is_some());
    }

    /// The `observedAt` a temperature Property carries, or `None` when the attribute lost it.
    ///
    /// Asserting on the attribute alone is not enough: the attribute is emitted either way, and it
    /// is the sub-property that goes missing.
    fn observed_at_of(result: &NgsiLdEntity) -> Option<DateTime<Utc>> {
        let Some(NgsiLdAttributeWrapper::Single(attr)) = result.attributes.get(&name("temperature")) else {
            panic!("expected a single property");
        };
        let NgsiLdAttribute::Property(property) = attr.as_ref() else {
            panic!("expected a property");
        };
        property.observed_at
    }

    /// An entity whose `temperature` carries `expires_at` as its `expiresAt` text.
    fn entity_expires_at(expires_at: &str) -> (Entity, Arc<CompiledEntityTemplate>) {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { temperature: { source: "{{ t }}", transformation: "float", properties: { expiresAt: { source: "{{ until }}" } } } } }"#,
        );
        let value_map = values(vec![("temperature", single(Value::try_from(20.0).unwrap()))]);
        let mut metadata = IndexMap::default();
        let shared = qualified(QualifierValues::builder().expires_at(Some(qualifier(json!(expires_at)))).build());
        metadata.insert(name("temperature"), MetadataStorage::shared(shared));
        let mut entity = Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), None, None, IndexMap::default(), Some(value_map));
        entity.set_metadata(Some(metadata));

        (entity, mapping)
    }

    fn expires_at_of(result: &NgsiLdEntity) -> Option<DateTime<Utc>> {
        let Some(NgsiLdAttributeWrapper::Single(attr)) = result.attributes.get(&name("temperature")) else {
            panic!("expected a single property");
        };
        let NgsiLdAttribute::Property(property) = attr.as_ref() else {
            panic!("expected a property");
        };
        property.expires_at
    }

    /// A sensor entity whose temperature carries `observed_at` as its `observedAt` qualifier.
    fn entity_observed_at(observed_at: &str) -> (Entity, Arc<CompiledEntityTemplate>) {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { temperature: { source: "{{ t }}", transformation: "float", properties: { observedAt: { source: "{{ ts }}" } } } } }"#,
        );
        let value_map = values(vec![("temperature", single(Value::try_from(20.0).unwrap()))]);
        let mut metadata = IndexMap::default();
        let shared = qualified(QualifierValues::builder().observed_at(Some(qualifier(json!(observed_at)))).build());
        metadata.insert(name("temperature"), MetadataStorage::shared(shared));
        let mut entity = Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), None, None, IndexMap::default(), Some(value_map));
        entity.set_metadata(Some(metadata));

        (entity, mapping)
    }

    #[test]
    fn every_supported_observed_at_spelling_lands_on_the_property_as_the_same_instant() {
        let expected = Utc.with_ymd_and_hms(2026, 3, 1, 11, 4, 35).unwrap();

        for spelling in [
            "2026-03-01 11:04:35+00:00",
            "2026-03-01 11:04:35+0000",
            "2026-03-01T11:04:35+00:00",
            "2026-03-01T11:04:35Z",
            "2026-03-01 11:04:35",
            "2026-03-01 13:04:35+02:00",
        ] {
            let losses = QualifierLosses::new();
            let (entity, mapping) = entity_observed_at(spelling);

            let result = NgsiLdTransformer::new().transform(Mapped::new(entity, mapping), &losses).unwrap();

            assert_eq!(observed_at_of(&result), Some(expected), "mismatch for {spelling:?}");
            assert!(losses.timestamps.is_empty(), "{spelling:?} was recorded as unreadable");
        }
    }

    #[test]
    fn an_expires_at_qualifier_is_lifted_onto_the_attribute_it_declares() {
        let (entity, mapping) = entity_expires_at("2026-10-25T13:00:00Z");

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        assert_eq!(expires_at_of(&result), Some(Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap()));
    }

    #[test]
    fn an_entity_expires_at_lands_on_the_built_entity_beside_its_scope() {
        let mapping = mapping(r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: {} }"#);
        let scope = NgsiLdScope::from_scopes(vec![ScopeBuf::new("/Ljubljana").unwrap()]);
        let expires_at = Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap();
        let entity = Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), scope, Some(expires_at), IndexMap::default(), None);

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        assert_eq!(result.expires_at, Some(expires_at));
        assert!(result.scope.is_some());
    }

    #[test]
    fn an_unreadable_expires_at_is_recorded_and_the_attribute_publishes_without_it() {
        let losses = QualifierLosses::new();
        let (entity, mapping) = entity_expires_at("the day after tomorrow");

        let result = NgsiLdTransformer::new().transform(Mapped::new(entity, mapping), &losses).unwrap();

        assert_eq!(expires_at_of(&result), None);
        let entries = BatchSink::from(losses.timestamps).into_entries().collect::<Vec<_>>();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].0,
            AttributeLoss {
                loss: TimestampLoss::ExpiresAt,
                attribute: Sited::new(None, AttributePath::top_level(name("temperature")))
            }
        );
        assert_eq!(entries[0].1.example.as_ref(), "the day after tomorrow");
    }

    #[test]
    fn an_unreadable_observed_at_is_recorded_against_the_attribute_that_still_publishes() {
        let losses = QualifierLosses::new();
        let (entity, mapping) = entity_observed_at("the third of March");

        let result = NgsiLdTransformer::new().transform(Mapped::new(entity, mapping), &losses).unwrap();

        // The attribute publishes without the qualifier, which is exactly why the loss has to be
        // named: nothing in the emitted entity says the qualifier was ever meant to be there.
        assert!(result.attributes.contains_key(&name("temperature")));
        assert_eq!(observed_at_of(&result), None);

        let entries = BatchSink::from(losses.timestamps).into_entries().collect::<Vec<_>>();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].0,
            AttributeLoss {
                loss: TimestampLoss::ObservedAt,
                attribute: Sited::new(None, AttributePath::top_level(name("temperature")))
            }
        );
        assert_eq!(entries[0].1.example.as_ref(), "the third of March");
    }

    #[test]
    fn a_blank_observed_at_is_an_absent_qualifier_rather_than_an_unreadable_one() {
        let losses = QualifierLosses::new();
        let (entity, mapping) = entity_observed_at("   ");

        let result = NgsiLdTransformer::new().transform(Mapped::new(entity, mapping), &losses).unwrap();

        assert_eq!(observed_at_of(&result), None);
        assert!(losses.timestamps.is_empty());
    }

    #[test]
    fn instances_become_one_property_per_dataset_id_and_missing_instances_are_dropped() {
        let mapping = mapping(
            r#"{
                version: "v4",
                dataModel: "WeatherForecast",
                identity: { entityName: "F-{{ id }}" },
                attributes: {
                    temperature: {
                        type: "Property",
                        transformation: "float",
                        instances: [
                            { source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:model:a" } } },
                            { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:model:b" } } },
                            { source: "{{ c }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:model:c" } } },
                        ],
                    },
                },
            }"#,
        );
        // The middle instance is missing: a model that reported no value for this record, which must
        // leave no instance behind (ETSI GS CIM 009 v1.9.1 clause 4.5.5).
        let value_map = values(vec![(
            "temperature",
            instances(vec![Some(Value::try_from(1.0).unwrap()), None, Some(Value::try_from(3.0).unwrap())]),
        )]);
        let mut per_item = IndexMap::default();
        per_item.insert(
            name("temperature"),
            MetadataStorage::per_item(vec![
                dataset_entry("urn:ngsi-ld:dataset:model:a"),
                dataset_entry("urn:ngsi-ld:dataset:model:b"),
                dataset_entry("urn:ngsi-ld:dataset:model:c"),
            ]),
        );
        let mut entity = Entity::new(
            urn("urn:ngsi-ld:WeatherForecast:1"),
            json!({}),
            None,
            None,
            IndexMap::default(),
            Some(value_map),
        );
        entity.set_metadata(Some(per_item));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("temperature")) else {
            panic!("expected a multi-instance attribute");
        };
        assert_eq!(instances.len(), 2);
        let dataset_ids: Vec<&str> = instances
            .iter()
            .map(|attr| {
                let NgsiLdAttribute::Property(property) = attr else {
                    panic!("expected a property instance, got {attr:?}");
                };
                property.dataset_id.as_ref().map(DatasetId::as_str).expect("instance carries a datasetId")
            })
            .collect();
        assert_eq!(dataset_ids, vec!["urn:ngsi-ld:dataset:model:a", "urn:ngsi-ld:dataset:model:c"]);
    }

    #[test]
    fn relationship_instances_become_a_multi_of_relationships_with_distinct_dataset_ids() {
        let mapping = mapping(
            r#"{
                version: "v4",
                dataModel: "dataModel.Aeronautics/Flight",
                identity: { entityName: "F-{{ id }}" },
                attributes: {
                    servesAirport: {
                        type: "Relationship",
                        target: { entity: "Airport" },
                        instances: [
                            { source: "{{ dep }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:departure" } } },
                            { source: "{{ arr }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:arrival" } } },
                        ],
                    },
                },
            }"#,
        );
        let mut metadata = IndexMap::default();
        metadata.insert(
            name("servesAirport"),
            MetadataStorage::per_item(vec![
                dataset_entry("urn:ngsi-ld:dataset:role:departure"),
                dataset_entry("urn:ngsi-ld:dataset:role:arrival"),
            ]),
        );
        let mut entity = Entity::new(urn("urn:ngsi-ld:Flight:1"), json!({}), None, None, IndexMap::default(), None);
        entity.set_metadata(Some(metadata));
        entity.set_instance_relationships(Some(instance_relationships(
            "servesAirport",
            &[(0, &["urn:ngsi-ld:Airport:535"]), (1, &["urn:ngsi-ld:Airport:340"])],
        )));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("servesAirport")) else {
            panic!("expected a multi-instance relationship");
        };
        assert_eq!(instances.len(), 2);
        let NgsiLdAttribute::Relationship(NgsiLdRelationship { object, object_type, .. }) = &instances[0] else {
            panic!("expected a relationship instance");
        };
        assert_eq!(*object, vec1![urn("urn:ngsi-ld:Airport:535")]);
        assert_eq!(*object_type, Some(EntityTypes::from(name("Airport"))));
        assert_eq!(
            relationship_dataset_ids(instances),
            vec![Some("urn:ngsi-ld:dataset:role:departure"), Some("urn:ngsi-ld:dataset:role:arrival")]
        );
    }

    #[test]
    fn a_relationship_instance_without_an_object_leaves_the_others_on_their_own_dataset_ids() {
        // Three instances were declared and each has its metadata entry, but the middle one minted no
        // object, so it has no objects under its index and the arrival object keeps index 2.
        let mapping = mapping(
            r#"{
                version: "v4",
                dataModel: "dataModel.Aeronautics/Flight",
                identity: { entityName: "F-{{ id }}" },
                attributes: {
                    servesAirport: {
                        type: "Relationship",
                        target: { entity: "Airport" },
                        instances: [
                            { source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:departure" } } },
                            { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:via" } } },
                            { source: "{{ c }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:arrival" } } },
                        ],
                    },
                },
            }"#,
        );
        let mut metadata = IndexMap::default();
        metadata.insert(
            name("servesAirport"),
            MetadataStorage::per_item(vec![
                dataset_entry("urn:ngsi-ld:dataset:role:departure"),
                dataset_entry("urn:ngsi-ld:dataset:role:via"),
                dataset_entry("urn:ngsi-ld:dataset:role:arrival"),
            ]),
        );
        let mut entity = Entity::new(urn("urn:ngsi-ld:Flight:1"), json!({}), None, None, IndexMap::default(), None);
        entity.set_metadata(Some(metadata));
        entity.set_instance_relationships(Some(instance_relationships(
            "servesAirport",
            &[(0, &["urn:ngsi-ld:Airport:1"]), (2, &["urn:ngsi-ld:Airport:3"])],
        )));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("servesAirport")) else {
            panic!("expected a multi-instance relationship");
        };
        assert_eq!(
            relationship_dataset_ids(instances),
            vec![Some("urn:ngsi-ld:dataset:role:departure"), Some("urn:ngsi-ld:dataset:role:arrival")]
        );
    }

    #[test]
    fn list_relationship_instances_become_a_multi_of_list_relationships() {
        let mapping = mapping(
            r#"{
                version: "v4",
                dataModel: "Route",
                identity: { entityName: "R-{{ id }}" },
                attributes: {
                    servesAirports: {
                        type: "ListRelationship",
                        target: { entity: "Airport" },
                        instances: [
                            { source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:departure" } } },
                            { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:arrival" } } },
                        ],
                    },
                },
            }"#,
        );
        let mut metadata = IndexMap::default();
        metadata.insert(
            name("servesAirports"),
            MetadataStorage::per_item(vec![
                dataset_entry("urn:ngsi-ld:dataset:role:departure"),
                dataset_entry("urn:ngsi-ld:dataset:role:arrival"),
            ]),
        );
        let mut entity = Entity::new(urn("urn:ngsi-ld:Route:1"), json!({}), None, None, IndexMap::default(), None);
        entity.set_metadata(Some(metadata));
        entity.set_instance_relationships(Some(instance_relationships(
            "servesAirports",
            &[(0, &["urn:ngsi-ld:Airport:1", "urn:ngsi-ld:Airport:2"]), (1, &["urn:ngsi-ld:Airport:3"])],
        )));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("servesAirports")) else {
            panic!("expected a multi-instance list relationship");
        };
        assert_eq!(instances.len(), 2);
        let lists: Vec<&NgsiLdListRelationship> = instances
            .iter()
            .map(|attr| {
                let NgsiLdAttribute::ListRelationship(list) = attr else {
                    panic!("expected a list relationship instance, got {attr:?}");
                };
                list
            })
            .collect();
        assert_eq!(lists[0].object_list, vec![urn("urn:ngsi-ld:Airport:1"), urn("urn:ngsi-ld:Airport:2")]);
        assert_eq!(lists[0].object_type, Some(EntityTypes::from(name("Airport"))));
        assert_eq!(lists[0].dataset_id.as_ref().map(DatasetId::as_str), Some("urn:ngsi-ld:dataset:role:departure"));
        assert_eq!(lists[1].object_list, vec![urn("urn:ngsi-ld:Airport:3")]);
        assert_eq!(lists[1].dataset_id.as_ref().map(DatasetId::as_str), Some("urn:ngsi-ld:dataset:role:arrival"));
    }

    #[test]
    fn a_list_relationship_instance_without_objects_leaves_the_others_on_their_own_dataset_ids() {
        let mapping = mapping(
            r#"{
                version: "v4",
                dataModel: "Route",
                identity: { entityName: "R-{{ id }}" },
                attributes: {
                    servesAirports: {
                        type: "ListRelationship",
                        target: { entity: "Airport" },
                        instances: [
                            { source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:departure" } } },
                            { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:via" } } },
                            { source: "{{ c }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:arrival" } } },
                        ],
                    },
                },
            }"#,
        );
        let mut metadata = IndexMap::default();
        metadata.insert(
            name("servesAirports"),
            MetadataStorage::per_item(vec![
                dataset_entry("urn:ngsi-ld:dataset:role:departure"),
                dataset_entry("urn:ngsi-ld:dataset:role:via"),
                dataset_entry("urn:ngsi-ld:dataset:role:arrival"),
            ]),
        );
        let mut entity = Entity::new(urn("urn:ngsi-ld:Route:1"), json!({}), None, None, IndexMap::default(), None);
        entity.set_metadata(Some(metadata));
        entity.set_instance_relationships(Some(instance_relationships(
            "servesAirports",
            &[(0, &["urn:ngsi-ld:Airport:1"]), (2, &["urn:ngsi-ld:Airport:3", "urn:ngsi-ld:Airport:4"])],
        )));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("servesAirports")) else {
            panic!("expected a multi-instance list relationship");
        };
        let lists: Vec<(&[NgsiLdUri], Option<&str>)> = instances
            .iter()
            .map(|attr| {
                let NgsiLdAttribute::ListRelationship(list) = attr else {
                    panic!("expected a list relationship instance, got {attr:?}");
                };
                (list.object_list.as_slice(), list.dataset_id.as_ref().map(DatasetId::as_str))
            })
            .collect();
        assert_eq!(
            lists,
            [
                (&[urn("urn:ngsi-ld:Airport:1")][..], Some("urn:ngsi-ld:dataset:role:departure")),
                (
                    &[urn("urn:ngsi-ld:Airport:3"), urn("urn:ngsi-ld:Airport:4")][..],
                    Some("urn:ngsi-ld:dataset:role:arrival")
                ),
            ]
        );
    }

    /// Every unusable `datasetId` `losses` recorded, as its attribute, its first text, and how often
    /// one was met.
    fn unusable_dataset_ids(losses: QualifierLosses) -> Vec<(String, String, u64)> {
        BatchSink::from(losses.dataset_ids)
            .into_entries()
            .map(|(attribute, record)| (attribute.to_string(), record.example.into_string(), record.occurrences.get()))
            .collect()
    }

    /// One unusable `datasetId` record, as [`unusable_dataset_ids`] lists it.
    fn dataset_id_loss(attribute: &str, text: &str, occurrences: u64) -> (String, String, u64) {
        (attribute.to_owned(), text.to_owned(), occurrences)
    }

    /// A `WeatherForecast` whose two `temperature` instances read 21.5 and 22.0, under the
    /// `datasetId`s `ecmwf` and `gfs`.
    fn forecast(ecmwf: &str, gfs: &str) -> (Entity, Arc<CompiledEntityTemplate>) {
        let mapping = mapping(
            r#"{
                version: "v4",
                dataModel: "WeatherForecast",
                identity: { entityName: "{{ station }}" },
                attributes: {
                    temperature: {
                        transformation: "float",
                        instances: [
                            { source: "{{ ecmwf }}", properties: { datasetId: { source: "{{ ecmwf_model }}" } } },
                            { source: "{{ gfs }}", properties: { datasetId: { source: "{{ gfs_model }}" } } },
                        ],
                    },
                },
            }"#,
        );
        let value_map = values(vec![(
            "temperature",
            instances(vec![Some(Value::try_from(21.5).unwrap()), Some(Value::try_from(22.0).unwrap())]),
        )]);
        let metadata = IndexMap::from_iter([(name("temperature"), MetadataStorage::per_item(vec![dataset_entry(ecmwf), dataset_entry(gfs)]))]);
        let mut entity = Entity::new(
            urn("urn:ngsi-ld:WeatherForecast:S1"),
            json!({}),
            None,
            None,
            IndexMap::default(),
            Some(value_map),
        );
        entity.set_metadata(Some(metadata));

        (entity, mapping)
    }

    /// Every `temperature` instance, as its value and its `datasetId`.
    fn temperature_instances(result: &NgsiLdEntity) -> Vec<(&Value, Option<&str>)> {
        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("temperature")) else {
            panic!("expected a multi-instance temperature");
        };
        instances
            .iter()
            .map(|attr| {
                let NgsiLdAttribute::Property(property) = attr else {
                    panic!("expected a property instance, got {attr:?}");
                };
                (&property.value, property.dataset_id.as_ref().map(DatasetId::as_str))
            })
            .collect()
    }

    #[test]
    fn a_property_instance_whose_dataset_id_is_no_uri_is_dropped_and_recorded() {
        let (entity, mapping) = forecast("urn:ngsi-ld:Dataset:ecmwf", "gfs model");
        let losses = QualifierLosses::new();

        let result = NgsiLdTransformer::new().transform(Mapped::new(entity, mapping), &losses).unwrap();

        assert_eq!(
            temperature_instances(&result),
            [(&Value::try_from(21.5).unwrap(), Some("urn:ngsi-ld:Dataset:ecmwf"))]
        );
        assert_eq!(unusable_dataset_ids(losses), [dataset_id_loss("temperature", "gfs model", 1)]);
    }

    #[test]
    fn an_instance_of_an_entity_a_mapping_format_v5_template_produced_is_recorded_beneath_the_entity() {
        let (mut entity, mapping) = forecast("urn:ngsi-ld:Dataset:ecmwf", "gfs model");
        entity.set_template_sites(
            [Some(EntitySite::new(EntityLabel::new("models").unwrap(), Some(ItemPosition::of_index(1))))]
                .into_iter()
                .collect(),
        );
        let losses = QualifierLosses::new();

        NgsiLdTransformer::new().transform(Mapped::new(entity, mapping), &losses).unwrap();

        assert_eq!(unusable_dataset_ids(losses), [dataset_id_loss("models[2].temperature", "gfs model", 1)]);
    }

    #[test]
    fn an_instance_whose_dataset_id_is_an_absolute_uri_that_is_no_urn_carries_it_as_written() {
        let (entity, mapping) = forecast("urn:ngsi-ld:Dataset:ecmwf", "https://example.org/datasets/gfs");
        let losses = QualifierLosses::new();

        let result = NgsiLdTransformer::new().transform(Mapped::new(entity, mapping), &losses).unwrap();

        assert_eq!(
            temperature_instances(&result),
            [
                (&Value::try_from(21.5).unwrap(), Some("urn:ngsi-ld:Dataset:ecmwf")),
                (&Value::try_from(22.0).unwrap(), Some("https://example.org/datasets/gfs")),
            ]
        );
        assert!(losses.dataset_ids.is_empty());
    }

    #[test]
    fn a_single_property_whose_dataset_id_is_no_uri_is_dropped_and_recorded() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { temperature: { source: "{{ t }}", transformation: "float", properties: { datasetId: { source: "{{ model }}" } } } } }"#,
        );
        let value_map = values(vec![("temperature", single(Value::try_from(20.0).unwrap()))]);
        let metadata = IndexMap::from_iter([(name("temperature"), MetadataStorage::shared(dataset_entry("gfs model")))]);
        let mut entity = Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), None, None, IndexMap::default(), Some(value_map));
        entity.set_metadata(Some(metadata));
        let losses = QualifierLosses::new();

        let result = NgsiLdTransformer::new().transform(Mapped::new(entity, mapping), &losses).unwrap();

        assert!(result.attributes.get(&name("temperature")).is_none(), "{result:?}");
        assert_eq!(unusable_dataset_ids(losses), [dataset_id_loss("temperature", "gfs model", 1)]);
    }

    #[test]
    fn a_relationship_instance_whose_dataset_id_is_no_uri_is_dropped_and_the_other_kept() {
        let mapping = mapping(
            r#"{
                version: "v4",
                dataModel: "dataModel.Aeronautics/Flight",
                identity: { entityName: "F-{{ id }}" },
                attributes: {
                    servesAirport: {
                        type: "Relationship",
                        target: { entity: "Airport" },
                        instances: [
                            { source: "{{ dep }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:departure" } } },
                            { source: "{{ arr }}", properties: { datasetId: { source: "not a uri" } } },
                        ],
                    },
                },
            }"#,
        );
        let metadata = IndexMap::from_iter([(
            name("servesAirport"),
            MetadataStorage::per_item(vec![dataset_entry("urn:ngsi-ld:dataset:role:departure"), dataset_entry("not a uri")]),
        )]);
        let mut entity = Entity::new(urn("urn:ngsi-ld:Flight:1"), json!({}), None, None, IndexMap::default(), None);
        entity.set_metadata(Some(metadata));
        entity.set_instance_relationships(Some(instance_relationships(
            "servesAirport",
            &[(0, &["urn:ngsi-ld:Airport:535"]), (1, &["urn:ngsi-ld:Airport:340"])],
        )));
        let losses = QualifierLosses::new();

        let result = NgsiLdTransformer::new().transform(Mapped::new(entity, mapping), &losses).unwrap();

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("servesAirport")) else {
            panic!("expected a multi-instance relationship");
        };
        assert_eq!(relationship_dataset_ids(instances), vec![Some("urn:ngsi-ld:dataset:role:departure")]);
        assert_eq!(unusable_dataset_ids(losses), [dataset_id_loss("servesAirport", "not a uri", 1)]);
    }

    #[test]
    fn a_single_relationship_whose_dataset_id_is_no_uri_is_dropped() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Device", identity: { entityName: "D-{{ id }}" }, attributes: { controlledAsset: { type: "Relationship", source: "{{ asset }}", target: { entity: "Building" } } } }"#,
        );
        let relationships = IndexMap::from_iter([(name("controlledAsset"), vec![urn("urn:ngsi-ld:Building:9")])]);
        let metadata = IndexMap::from_iter([(name("controlledAsset"), MetadataStorage::shared(dataset_entry("not a uri")))]);
        let mut entity = Entity::new(urn("urn:ngsi-ld:Device:1"), json!({}), None, None, relationships, None);
        entity.set_metadata(Some(metadata));
        let losses = QualifierLosses::new();

        let result = NgsiLdTransformer::new().transform(Mapped::new(entity, mapping), &losses).unwrap();

        assert!(result.attributes.is_empty(), "{result:?}");
        assert_eq!(unusable_dataset_ids(losses), [dataset_id_loss("controlledAsset", "not a uri", 1)]);
    }

    #[test]
    fn a_plain_list_relationship_carries_its_dataset_id() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Device", identity: { entityName: "D-{{ id }}" }, attributes: { assets: { type: "ListRelationship", source: "{{ assets }}", target: { entity: "Building" } } } }"#,
        );
        let relationships = IndexMap::from_iter([(name("assets"), vec![urn("urn:ngsi-ld:Building:1"), urn("urn:ngsi-ld:Building:2")])]);
        let metadata = IndexMap::from_iter([(name("assets"), MetadataStorage::shared(dataset_entry("urn:ngsi-ld:Dataset:a")))]);
        let mut entity = Entity::new(urn("urn:ngsi-ld:Device:1"), json!({}), None, None, relationships, None);
        entity.set_metadata(Some(metadata));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Single(attr)) = result.attributes.get(&name("assets")) else {
            panic!("expected a single list relationship");
        };
        let NgsiLdAttribute::ListRelationship(relationship) = attr.as_ref() else {
            panic!("expected a list relationship");
        };
        assert_eq!(relationship.dataset_id.as_ref().map(DatasetId::as_str), Some("urn:ngsi-ld:Dataset:a"));
    }

    #[test]
    fn a_list_relationship_instance_whose_dataset_id_is_no_uri_is_dropped_and_the_other_kept() {
        let mapping = mapping(
            r#"{
                version: "v4",
                dataModel: "Route",
                identity: { entityName: "R-{{ id }}" },
                attributes: {
                    servesAirports: {
                        type: "ListRelationship",
                        target: { entity: "Airport" },
                        instances: [
                            { source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:departure" } } },
                            { source: "{{ b }}", properties: { datasetId: { source: "not a uri" } } },
                        ],
                    },
                },
            }"#,
        );
        let metadata = IndexMap::from_iter([(
            name("servesAirports"),
            MetadataStorage::per_item(vec![dataset_entry("urn:ngsi-ld:dataset:role:departure"), dataset_entry("not a uri")]),
        )]);
        let mut entity = Entity::new(urn("urn:ngsi-ld:Route:1"), json!({}), None, None, IndexMap::default(), None);
        entity.set_metadata(Some(metadata));
        entity.set_instance_relationships(Some(instance_relationships(
            "servesAirports",
            &[(0, &["urn:ngsi-ld:Airport:1"]), (1, &["urn:ngsi-ld:Airport:2"])],
        )));
        let losses = QualifierLosses::new();

        let result = NgsiLdTransformer::new().transform(Mapped::new(entity, mapping), &losses).unwrap();

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("servesAirports")) else {
            panic!("expected a multi-instance list relationship");
        };
        let lists: Vec<(&[NgsiLdUri], Option<&str>)> = instances
            .iter()
            .map(|attr| {
                let NgsiLdAttribute::ListRelationship(list) = attr else {
                    panic!("expected a list relationship instance, got {attr:?}");
                };
                (list.object_list.as_slice(), list.dataset_id.as_ref().map(DatasetId::as_str))
            })
            .collect();
        assert_eq!(lists, [(&[urn("urn:ngsi-ld:Airport:1")][..], Some("urn:ngsi-ld:dataset:role:departure"))]);
        assert_eq!(unusable_dataset_ids(losses), [dataset_id_loss("servesAirports", "not a uri", 1)]);
    }

    #[test]
    fn geo_property_instances_become_a_multi_with_distinct_dataset_ids() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { location: { type: "GeoProperty", instances: [ { source: "{{ a }}" }, { source: "{{ b }}" } ] } } }"#,
        );
        // Extraction types every instance's geometry, so each arrives as one already.
        let point = |coordinates: [f64; 2]| {
            Value::Geospatial(Box::new(NgsiLdGeometry::Point {
                coordinates: coordinates.into(),
            }))
        };
        let value_map = values(vec![("location", instances(vec![Some(point([1.0, 2.0])), Some(point([3.0, 4.0]))]))]);
        let mut metadata = IndexMap::default();
        metadata.insert(
            name("location"),
            MetadataStorage::per_item(vec![dataset_entry("urn:ngsi-ld:dataset:a"), dataset_entry("urn:ngsi-ld:dataset:b")]),
        );
        let mut entity = Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), None, None, IndexMap::default(), Some(value_map));
        entity.set_metadata(Some(metadata));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("location")) else {
            panic!("expected a multi-instance geo property");
        };
        assert_eq!(instances.len(), 2);
        let dataset_ids: Vec<Option<&str>> = instances
            .iter()
            .map(|attr| {
                let NgsiLdAttribute::GeoProperty(geo) = attr else {
                    panic!("expected a geo property instance, got {attr:?}");
                };
                geo.dataset_id.as_ref().map(DatasetId::as_str)
            })
            .collect();
        assert_eq!(dataset_ids, vec![Some("urn:ngsi-ld:dataset:a"), Some("urn:ngsi-ld:dataset:b")]);
    }

    #[test]
    fn a_missing_vocab_property_instance_is_dropped_without_shifting_dataset_ids() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { category: { type: "VocabProperty", instances: [ { source: "{{ a }}" }, { source: "{{ b }}" }, { source: "{{ c }}" } ] } } }"#,
        );
        // Extraction refused the middle instance, so it arrives missing; the survivors keep their own
        // datasetIds because metadata is selected by original index (clause 4.5.5).
        let vocab = |iri: &str| Some(AttributeContent::Vocab(vec1::vec1![VocabTerm::new(iri).unwrap()]));
        let value_map = values(vec![(
            "category",
            ResolvedAttribute::per_declaration(vec![vocab("https://example.org/a"), None, vocab("https://example.org/c")]),
        )]);
        let mut metadata = IndexMap::default();
        metadata.insert(
            name("category"),
            MetadataStorage::per_item(vec![
                dataset_entry("urn:ngsi-ld:dataset:a"),
                dataset_entry("urn:ngsi-ld:dataset:b"),
                dataset_entry("urn:ngsi-ld:dataset:c"),
            ]),
        );
        let mut entity = Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), None, None, IndexMap::default(), Some(value_map));
        entity.set_metadata(Some(metadata));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("category")) else {
            panic!("expected a multi-instance vocab property");
        };
        assert_eq!(instances.len(), 2);
        let dataset_ids: Vec<Option<&str>> = instances
            .iter()
            .map(|attr| {
                let NgsiLdAttribute::VocabProperty(vocab) = attr else {
                    panic!("expected a vocab property instance, got {attr:?}");
                };
                vocab.dataset_id.as_ref().map(DatasetId::as_str)
            })
            .collect();
        assert_eq!(dataset_ids, vec![Some("urn:ngsi-ld:dataset:a"), Some("urn:ngsi-ld:dataset:c")]);
    }

    #[test]
    fn language_list_and_json_property_instances_each_become_a_multi() {
        let cases = [
            (
                r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { label: { type: "LanguageProperty", instances: [ { source: "{{ a }}" }, { source: "{{ b }}" } ] } } }"#,
                "label",
                ResolvedAttribute::per_declaration(
                    ["hello", "world"]
                        .into_iter()
                        .map(|text| {
                            Some(AttributeContent::Language(
                                [(LanguageKey::new("en").unwrap(), LocalizedText::from(text.to_owned()))].into_iter().collect(),
                            ))
                        })
                        .collect(),
                ),
            ),
            (
                r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { tags: { type: "ListProperty", instances: [ { source: "{{ a }}" }, { source: "{{ b }}" } ] } } }"#,
                "tags",
                instances(vec![
                    Some(Value::try_from(json!(["x", "y"])).unwrap()),
                    Some(Value::try_from(json!(["z"])).unwrap()),
                ]),
            ),
            (
                r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { payload: { type: "JsonProperty", instances: [ { source: "{{ a }}" }, { source: "{{ b }}" } ] } } }"#,
                "payload",
                ResolvedAttribute::per_declaration(vec![
                    Some(AttributeContent::Json(JsonPayload::try_from(json!({"k": 1})).unwrap())),
                    Some(AttributeContent::Json(JsonPayload::try_from(json!({"k": null})).unwrap())),
                ]),
            ),
        ];

        for (document, key, array) in cases {
            let mapping = mapping(document);
            let value_map = values(vec![(key, array)]);
            let mut metadata = IndexMap::default();
            metadata.insert(
                name(key),
                MetadataStorage::per_item(vec![dataset_entry("urn:ngsi-ld:dataset:a"), dataset_entry("urn:ngsi-ld:dataset:b")]),
            );
            let mut entity = Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), None, None, IndexMap::default(), Some(value_map));
            entity.set_metadata(Some(metadata));

            let result = NgsiLdTransformer::new()
                .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
                .unwrap();

            let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name(key)) else {
                panic!("expected a multi-instance attribute for {key}");
            };
            assert_eq!(instances.len(), 2, "expected two instances for {key}");
        }
    }

    #[test]
    fn a_relationship_carrying_a_nested_relationship_holds_it_in_its_attributes() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Movie", identity: { entityName: "M-{{ id }}" }, attributes: { hasLeadActor: { type: "Relationship", source: "{{ actor }}", target: { entity: "Person" } } } }"#,
        );
        let mut relationships = IndexMap::default();
        relationships.insert(name("hasLeadActor"), vec![urn("urn:ngsi-ld:Person:31")]);
        let shared = AttributeMetadata::new(
            QualifierValues::default(),
            SubAttributes::from_iter([(
                name("playsCharacter"),
                SubAttributeInstances::Single(Box::new(SubAttribute::new_relationship(
                    NgsiLdAttributeKind::Relationship,
                    Value::try_from(json!("urn:ngsi-ld:Character:JackSparrow")).unwrap(),
                    Some(name("Character").into()),
                    AttributeMetadata::default(),
                ))),
            )]),
        );
        let mut metadata = IndexMap::default();
        metadata.insert(name("hasLeadActor"), MetadataStorage::shared(shared));
        let mut entity = Entity::new(urn("urn:ngsi-ld:Movie:1"), json!({}), None, None, relationships, None);
        entity.set_metadata(Some(metadata));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Single(attr)) = result.attributes.get(&name("hasLeadActor")) else {
            panic!("expected a single relationship");
        };
        let NgsiLdAttribute::Relationship(relationship) = attr.as_ref() else {
            panic!("expected a relationship");
        };
        let nested = relationship.attributes.get(&name("playsCharacter")).map(Box::as_ref);
        let Some(NgsiLdAttributeWrapper::Single(nested)) = nested else {
            panic!("expected a nested relationship sub-attribute");
        };
        let NgsiLdAttribute::Relationship(nested) = nested.as_ref() else {
            panic!("expected a nested relationship");
        };
        assert_eq!(nested.object.first().to_string(), "urn:ngsi-ld:Character:JackSparrow");
        assert_eq!(nested.object_type, Some(EntityTypes::from(name("Character"))));
    }

    #[test]
    fn a_list_relationship_carries_its_shared_sub_attributes() {
        let mapping = mapping(
            r#"{ version: "v4", dataModel: "Movie", identity: { entityName: "M-{{ id }}" }, attributes: { hasCast: { type: "ListRelationship", source: "{{ cast }}", target: { entity: "Person" } } } }"#,
        );
        let mut relationships = IndexMap::default();
        relationships.insert(name("hasCast"), vec![urn("urn:ngsi-ld:Person:1"), urn("urn:ngsi-ld:Person:2")]);
        let shared = AttributeMetadata::new(
            QualifierValues::default(),
            SubAttributes::from_iter([(
                name("castSize"),
                SubAttributeInstances::Single(Box::new(SubAttribute::new(
                    NgsiLdAttributeKind::Property,
                    AttributeContent::Value(Value::try_from(json!(2)).unwrap()),
                    AttributeMetadata::default(),
                ))),
            )]),
        );
        let mut metadata = IndexMap::default();
        metadata.insert(name("hasCast"), MetadataStorage::shared(shared));
        let mut entity = Entity::new(urn("urn:ngsi-ld:Movie:1"), json!({}), None, None, relationships, None);
        entity.set_metadata(Some(metadata));

        let result = NgsiLdTransformer::new()
            .transform(Mapped::new(entity, mapping), &QualifierLosses::new())
            .unwrap();

        let Some(NgsiLdAttributeWrapper::Single(attr)) = result.attributes.get(&name("hasCast")) else {
            panic!("expected a single list relationship");
        };
        let NgsiLdAttribute::ListRelationship(list) = attr.as_ref() else {
            panic!("expected a list relationship");
        };
        assert_eq!(list.object_list.len(), 2);
        assert!(list.attributes.contains_key(&name("castSize")));
    }

    #[test]
    fn a_sequential_batch_transforms_every_entity() {
        let mapping = mapping(r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: {} }"#);
        let batch = vec![
            Mapped::new(
                Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), None, None, IndexMap::default(), None),
                Arc::clone(&mapping),
            ),
            Mapped::new(
                Entity::new(urn("urn:ngsi-ld:Sensor:2"), json!({}), None, None, IndexMap::default(), None),
                mapping,
            ),
        ];

        let results = NgsiLdTransformer::new()
            .with_parallelism(Parallelism::Sequential)
            .transform_batch(batch, &QualifierLosses::new());

        assert_eq!(results.len(), 2);
        assert!(results.iter().all(Result::is_ok));
    }

    #[test]
    fn a_parallel_batch_transforms_every_entity() {
        let mapping = mapping(r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: {} }"#);
        let batch = vec![
            Mapped::new(
                Entity::new(urn("urn:ngsi-ld:Sensor:1"), json!({}), None, None, IndexMap::default(), None),
                Arc::clone(&mapping),
            ),
            Mapped::new(
                Entity::new(urn("urn:ngsi-ld:Sensor:2"), json!({}), None, None, IndexMap::default(), None),
                mapping,
            ),
        ];

        let results = NgsiLdTransformer::new()
            .with_parallelism(Parallelism::Parallel)
            .transform_batch(batch, &QualifierLosses::new());

        assert_eq!(results.len(), 2);
        assert!(results.iter().all(Result::is_ok));
    }

    /// A sensor mapping whose temperature attribute declares both qualifiers.
    fn qualified_mapping() -> Arc<CompiledEntityTemplate> {
        mapping(
            r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { temperature: { source: "{{ t }}", transformation: "float", properties: { observedAt: { source: "{{ ts }}" }, unitCode: { source: "{{ u }}" } } } } }"#,
        )
    }

    /// A sensor entity whose temperature carries the given `observedAt` and `unitCode`.
    fn qualified_entity(id: &str, observed_at: &str, unit_code: &str) -> Entity {
        let value_map = values(vec![("temperature", single(Value::try_from(20.0).unwrap()))]);
        let shared = qualified(
            QualifierValues::builder()
                .observed_at(Some(qualifier(json!(observed_at))))
                .unit_code(Some(qualifier(json!(unit_code))))
                .build(),
        );
        let mut metadata = IndexMap::default();
        metadata.insert(name("temperature"), MetadataStorage::shared(shared));
        let mut entity = Entity::new(urn(id), json!({}), None, None, IndexMap::default(), Some(value_map));
        entity.set_metadata(Some(metadata));
        entity
    }

    /// The temperature property of a transformed entity.
    fn temperature(entity: &NgsiLdEntity) -> &NgsiLdProperty {
        let Some(NgsiLdAttributeWrapper::Single(attr)) = entity.attributes.get(&name("temperature")) else {
            panic!("expected a single temperature property");
        };
        let NgsiLdAttribute::Property(property) = attr.as_ref() else {
            panic!("expected a property");
        };
        property
    }

    #[test]
    fn a_batch_sharing_one_unit_code_resolves_it_the_same_as_transforming_each_entity_alone() {
        let mapping = qualified_mapping();
        let batch = vec![
            Mapped::new(qualified_entity("urn:ngsi-ld:Sensor:1", "2026-04-03T22:00:20Z", "CEL"), Arc::clone(&mapping)),
            Mapped::new(qualified_entity("urn:ngsi-ld:Sensor:2", "2026-04-03T22:00:20Z", "CEL"), Arc::clone(&mapping)),
        ];
        let alone = NgsiLdTransformer::new()
            .transform(
                Mapped::new(qualified_entity("urn:ngsi-ld:Sensor:1", "2026-04-03T22:00:20Z", "CEL"), Arc::clone(&mapping)),
                &QualifierLosses::new(),
            )
            .unwrap();

        let results = NgsiLdTransformer::new()
            .with_parallelism(Parallelism::Parallel)
            .transform_batch(batch, &QualifierLosses::new());

        assert_eq!(results.len(), 2);
        for result in &results {
            let entity = result.as_ref().expect("transformed");
            assert_eq!(temperature(entity).unit_code, temperature(&alone).unit_code);
            assert_eq!(temperature(entity).unit_code, Some(UnitCode::Cel));
        }
    }

    #[test]
    fn a_batch_mixing_two_unit_codes_gives_each_entity_its_own() {
        let mapping = qualified_mapping();
        let batch = vec![
            Mapped::new(qualified_entity("urn:ngsi-ld:Sensor:1", "2026-04-03T22:00:20Z", "CEL"), Arc::clone(&mapping)),
            Mapped::new(qualified_entity("urn:ngsi-ld:Sensor:2", "2026-04-03T22:00:20Z", "KWH"), Arc::clone(&mapping)),
            Mapped::new(qualified_entity("urn:ngsi-ld:Sensor:3", "2026-04-03T22:00:20Z", "NOT-A-UNIT"), mapping),
        ];

        let results = NgsiLdTransformer::new()
            .with_parallelism(Parallelism::Sequential)
            .transform_batch(batch, &QualifierLosses::new())
            .into_iter()
            .map(|result| temperature(&result.expect("transformed")).unit_code)
            .collect::<Vec<Option<UnitCode>>>();

        assert_eq!(results, vec![Some(UnitCode::Cel), Some(UnitCode::Kwh), None]);
    }

    #[test]
    fn a_repeated_unknown_unit_code_is_counted_once_per_text() {
        let mapping = qualified_mapping();
        let batch = vec![
            Mapped::new(qualified_entity("urn:ngsi-ld:Sensor:1", "2026-04-03T22:00:20Z", "ug/m3x"), Arc::clone(&mapping)),
            Mapped::new(qualified_entity("urn:ngsi-ld:Sensor:2", "2026-04-03T22:00:20Z", "ug/m3x"), Arc::clone(&mapping)),
            Mapped::new(qualified_entity("urn:ngsi-ld:Sensor:3", "2026-04-03T22:00:20Z", "ug/m3x"), mapping),
        ];
        let losses = QualifierLosses::new();

        let results = NgsiLdTransformer::new().with_parallelism(Parallelism::Parallel).transform_batch(batch, &losses);

        for result in &results {
            assert_eq!(temperature(result.as_ref().expect("transformed")).unit_code, None);
        }
        let entries = BatchSink::from(losses.unit_codes)
            .into_entries()
            .map(|(key, record)| (key.attribute.to_string(), key.text.into_string(), record.occurrences().get()))
            .collect::<Vec<(String, String, u64)>>();
        assert_eq!(entries, [("temperature".to_owned(), "ug/m3x".to_owned(), 3)]);
    }

    #[test]
    fn an_unknown_unit_code_on_one_entity_is_recorded_once_and_the_attribute_publishes_without_it() {
        let losses = QualifierLosses::new();
        let entity = qualified_entity("urn:ngsi-ld:Sensor:1", "2026-04-03T22:00:20Z", "ug/m3x");

        let result = NgsiLdTransformer::new().transform(Mapped::new(entity, qualified_mapping()), &losses).unwrap();

        let property = temperature(&result);
        assert_eq!(property.unit_code, None);
        assert_eq!(property.value, Value::try_from(20.0).unwrap());
        let entries = BatchSink::from(losses.unit_codes)
            .into_entries()
            .map(|(key, record)| (key.attribute.to_string(), key.text.into_string(), record.occurrences().get()))
            .collect::<Vec<(String, String, u64)>>();
        assert_eq!(entries, [("temperature".to_owned(), "ug/m3x".to_owned(), 1)]);
    }

    #[test]
    fn two_entities_with_different_observed_at_values_each_parse_through_one_batch() {
        let mapping = qualified_mapping();
        let batch = vec![
            Mapped::new(qualified_entity("urn:ngsi-ld:Sensor:1", "2026-04-03T22:00:20Z", "CEL"), Arc::clone(&mapping)),
            Mapped::new(qualified_entity("urn:ngsi-ld:Sensor:2", "2026-04-03T23:15:00Z", "CEL"), mapping),
        ];

        let observed = NgsiLdTransformer::new()
            .with_parallelism(Parallelism::Sequential)
            .transform_batch(batch, &QualifierLosses::new())
            .into_iter()
            .map(|result| temperature(&result.expect("transformed")).observed_at)
            .collect::<Vec<Option<DateTime<Utc>>>>();

        assert!(observed[0].is_some());
        assert!(observed[1].is_some());
        assert_ne!(observed[0], observed[1]);
    }

    /// A forecast whose relationships are observed, each under the dataset its record names.
    const DATASET_RELATIONSHIPS: &str = r#"{
        version: "v5",
        entities: {
            forecast: {
                id: "urn:ngsi-ld:WeatherForecast:{{ id }}",
                type: "WeatherForecast",
                measuredBy: {
                    type: "Relationship",
                    object: "urn:ngsi-ld:Device:{{ device }}",
                    objectType: "Device",
                    datasetId: "urn:ngsi-ld:Dataset:{{ model }}",
                    observedAt: "{{ time }}",
                },
                calibratedBy: {
                    type: "ListRelationship",
                    objectList: ["urn:ngsi-ld:Device:{{ device }}"],
                    objectType: "Device",
                    datasetId: "urn:ngsi-ld:Dataset:{{ model }}",
                    observedAt: "{{ time }}",
                },
            },
        },
    }"#;

    /// An extracted forecast of `DATASET_RELATIONSHIPS` holding `resolved` for `attribute`, whose
    /// entries of metadata are `datasets`, and what the transformer builds of it, recording its losses
    /// in `losses`.
    fn dataset_relationship(attribute: &str, resolved: ResolvedAttribute, datasets: MetadataStorage, losses: &QualifierLosses) -> NgsiLdEntity {
        let (compiled, _) = compile_v5(DATASET_RELATIONSHIPS, Path::new("test.json5"), &mut TemplateRunner::new()).unwrap();
        let mut metadata = IndexMap::default();
        metadata.insert(name(attribute), datasets);
        let mut entity = Entity::new(
            urn("urn:ngsi-ld:WeatherForecast:S1"),
            json!({}),
            None,
            None,
            IndexMap::default(),
            Some(values(vec![(attribute, resolved)])),
        );
        entity.set_metadata(Some(metadata));

        NgsiLdTransformer::new()
            .transform(Mapped::new(entity, Arc::clone(&compiled.entities()[0])), losses)
            .unwrap()
    }

    /// The text `device` names as an instance's content.
    fn device_content(device: &str) -> AttributeContent {
        AttributeContent::Value(Value::String(format!("urn:ngsi-ld:Device:{device}").into()))
    }

    #[test]
    fn a_relationship_keyed_by_dataset_id_becomes_one_relationship_per_dataset_its_records_named() {
        let resolved = ResolvedAttribute::Instances(vec![
            ResolvedInstance::new(InstanceIndex::from(0), Some(device_content("E"))),
            ResolvedInstance::new(InstanceIndex::from(0), Some(device_content("G"))),
        ]);
        let datasets = MetadataStorage::per_item(vec![dataset_entry("urn:ngsi-ld:Dataset:ecmwf"), dataset_entry("urn:ngsi-ld:Dataset:gfs")]);

        let result = dataset_relationship("measuredBy", resolved, datasets, &QualifierLosses::new());

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("measuredBy")) else {
            panic!("expected a multi-instance relationship");
        };
        assert_eq!(
            relationship_dataset_ids(instances),
            vec![Some("urn:ngsi-ld:Dataset:ecmwf"), Some("urn:ngsi-ld:Dataset:gfs")]
        );
        let objects: Vec<_> = instances
            .iter()
            .map(|instance| {
                let NgsiLdAttribute::Relationship(NgsiLdRelationship { object, object_type, .. }) = instance else {
                    panic!("expected a relationship instance, got {instance:?}");
                };
                (object.clone(), object_type.clone())
            })
            .collect();
        let device = Some(EntityTypes::from(name("Device")));
        assert_eq!(
            objects,
            [
                (vec1![urn("urn:ngsi-ld:Device:E")], device.clone()),
                (vec1![urn("urn:ngsi-ld:Device:G")], device)
            ]
        );
    }

    #[test]
    fn a_relationship_instance_keyed_by_dataset_id_without_content_leaves_the_others_on_their_own_dataset_ids() {
        let resolved = ResolvedAttribute::Instances(vec![
            ResolvedInstance::new(InstanceIndex::from(0), None),
            ResolvedInstance::new(InstanceIndex::from(0), Some(device_content("G"))),
        ]);
        let datasets = MetadataStorage::per_item(vec![dataset_entry("urn:ngsi-ld:Dataset:ecmwf"), dataset_entry("urn:ngsi-ld:Dataset:gfs")]);

        let result = dataset_relationship("measuredBy", resolved, datasets, &QualifierLosses::new());

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("measuredBy")) else {
            panic!("expected a multi-instance relationship");
        };
        assert_eq!(relationship_dataset_ids(instances), vec![Some("urn:ngsi-ld:Dataset:gfs")]);
    }

    #[test]
    fn a_relationship_keyed_by_dataset_id_whose_records_named_one_dataset_becomes_one_relationship() {
        let resolved = ResolvedAttribute::Single(device_content("G"));
        let datasets = MetadataStorage::shared(dataset_entry("urn:ngsi-ld:Dataset:gfs"));

        let result = dataset_relationship("measuredBy", resolved, datasets, &QualifierLosses::new());

        let Some(NgsiLdAttributeWrapper::Single(instance)) = result.attributes.get(&name("measuredBy")) else {
            panic!("expected a single relationship");
        };
        let NgsiLdAttribute::Relationship(NgsiLdRelationship {
            object,
            object_type,
            dataset_id,
            ..
        }) = instance.as_ref()
        else {
            panic!("expected a relationship, got {instance:?}");
        };
        assert_eq!(*object, vec1![urn("urn:ngsi-ld:Device:G")]);
        assert_eq!(*object_type, Some(EntityTypes::from(name("Device"))));
        assert_eq!(dataset_id.as_ref().map(DatasetId::as_str), Some("urn:ngsi-ld:Dataset:gfs"));
    }

    #[test]
    fn a_list_relationship_keyed_by_dataset_id_becomes_one_list_relationship_per_dataset_holding_its_objects() {
        let objects = |devices: [&str; 2]| {
            Some(AttributeContent::Value(Value::Array(
                devices.map(|device| Value::String(format!("urn:ngsi-ld:Device:{device}").into())).to_vec(),
            )))
        };
        let resolved = ResolvedAttribute::Instances(vec![
            ResolvedInstance::new(InstanceIndex::from(0), objects(["E1", "E2"])),
            ResolvedInstance::new(InstanceIndex::from(0), objects(["G1", "G2"])),
        ]);
        let datasets = MetadataStorage::per_item(vec![dataset_entry("urn:ngsi-ld:Dataset:ecmwf"), dataset_entry("urn:ngsi-ld:Dataset:gfs")]);

        let result = dataset_relationship("calibratedBy", resolved, datasets, &QualifierLosses::new());

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("calibratedBy")) else {
            panic!("expected a multi-instance list relationship");
        };
        let lists: Vec<(Vec<NgsiLdUri>, Option<&str>)> = instances
            .iter()
            .map(|attr| {
                let NgsiLdAttribute::ListRelationship(list) = attr else {
                    panic!("expected a list relationship instance, got {attr:?}");
                };
                assert_eq!(list.object_type, Some(EntityTypes::from(name("Device"))));
                (list.object_list.clone(), list.dataset_id.as_ref().map(DatasetId::as_str))
            })
            .collect();
        assert_eq!(
            lists,
            [
                (
                    vec![urn("urn:ngsi-ld:Device:E1"), urn("urn:ngsi-ld:Device:E2")],
                    Some("urn:ngsi-ld:Dataset:ecmwf")
                ),
                (
                    vec![urn("urn:ngsi-ld:Device:G1"), urn("urn:ngsi-ld:Device:G2")],
                    Some("urn:ngsi-ld:Dataset:gfs")
                ),
            ]
        );
    }

    #[test]
    fn a_relationship_keyed_by_dataset_id_whose_instances_name_one_dataset_keeps_the_first() {
        let resolved = ResolvedAttribute::Instances(vec![
            ResolvedInstance::new(InstanceIndex::from(0), Some(device_content("E"))),
            ResolvedInstance::new(InstanceIndex::from(0), Some(device_content("G"))),
        ]);
        let datasets = MetadataStorage::per_item(vec![dataset_entry("urn:ngsi-ld:Dataset:gfs"), dataset_entry("urn:ngsi-ld:Dataset:gfs")]);

        let result = dataset_relationship("measuredBy", resolved, datasets, &QualifierLosses::new());

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("measuredBy")) else {
            panic!("expected a multi-instance relationship");
        };
        assert_eq!(relationship_dataset_ids(instances), vec![Some("urn:ngsi-ld:Dataset:gfs")]);
    }

    #[test]
    fn a_relationship_instance_keyed_by_dataset_id_whose_dataset_id_is_no_uri_is_dropped_and_recorded_as_a_property_s_is() {
        let resolved = ResolvedAttribute::Instances(vec![
            ResolvedInstance::new(InstanceIndex::from(0), Some(device_content("E"))),
            ResolvedInstance::new(InstanceIndex::from(0), Some(device_content("G"))),
        ]);
        let datasets = MetadataStorage::per_item(vec![dataset_entry("urn:ngsi-ld:Dataset:ecmwf"), dataset_entry("gfs model")]);
        let losses = QualifierLosses::new();

        let result = dataset_relationship("measuredBy", resolved, datasets, &losses);

        let Some(NgsiLdAttributeWrapper::Multi(instances)) = result.attributes.get(&name("measuredBy")) else {
            panic!("expected a multi-instance relationship");
        };
        assert_eq!(relationship_dataset_ids(instances), vec![Some("urn:ngsi-ld:Dataset:ecmwf")]);
        assert_eq!(unusable_dataset_ids(losses), [dataset_id_loss("measuredBy", "gfs model", 1)]);
    }

    #[test]
    fn a_single_relationship_keyed_by_dataset_id_whose_dataset_id_is_no_uri_is_dropped_and_recorded() {
        let resolved = ResolvedAttribute::Single(device_content("G"));
        let losses = QualifierLosses::new();

        let result = dataset_relationship("calibratedBy", resolved, MetadataStorage::shared(dataset_entry("gfs model")), &losses);

        assert_eq!(result.attributes.get(&name("calibratedBy")), None);
        assert_eq!(unusable_dataset_ids(losses), [dataset_id_loss("calibratedBy", "gfs model", 1)]);
    }
}
