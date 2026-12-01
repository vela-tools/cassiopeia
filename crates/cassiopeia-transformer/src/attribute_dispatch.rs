use crate::{
    attribute_builder::{build_geo_property, build_json_property, build_language_property, build_list_property, build_property, build_vocab_property},
    attribute_store::AttributeStore,
    entity_losses::EntityLosses,
    metadata::{MetadataSummary, transform_metadata},
    property_instances::build_multi_instance_attribute,
    qualifier_cache::QualifierCache,
    relationship_assembly::{
        build_keyed_relationship,
        build_list_relationship_attribute,
        build_multi_instance_list_relationship,
        build_multi_instance_relationship,
        build_single_relationship,
    },
};
use cassiopeia_ir::{attribute_content::AttributeContent, entity::AttributeValues, metadata::EntityMetadata, resolved_attribute::ResolvedAttribute};
use cassiopeia_mapping::document::{attribute_declaration::AttributeDeclaration, attribute_instances::AttributeInstances, template_form::Compiled};
use cassiopeia_ngsi_ld::{
    entity::{
        attribute::{NgsiLdAttributeWrapper, language_property::LanguageMap, vocab_term::VocabTerm},
        name::NameBuf,
    },
    value::{json_payload::JsonPayload, types::Value},
};
use vec1::Vec1;

/// Builds one NGSI-LD attribute from its mapping declaration and the entity's resolved data.
///
/// A property draws its value from the value map, a relationship its objects from the relationship
/// map, unless a declaration of it is keyed by the `datasetId` each record renders, when they are
/// the content of its instances and come from the value map too; consuming them here
/// (`swap_remove`) leaves any value with no declaration behind. An
/// attribute whose value or objects are absent, or whose `datasetId` is no URI, yields no attribute.
pub(crate) fn build_attribute(
    name: &NameBuf,
    instances: &AttributeInstances<Compiled>,
    store: &mut AttributeStore<'_>,
    cache: &mut QualifierCache<'_>,
    losses: EntityLosses<'_>,
) -> Option<NgsiLdAttributeWrapper> {
    let AttributeStore {
        values,
        relationships,
        instance_relationships,
        metadata,
    } = store;
    let metadata = *metadata;
    // Multi-attribute instances (ETSI GS CIM 009 v1.9.1 clause 4.5.5) are valid on every reified
    // attribute kind, and every instance shares its type with the first; each family reads its
    // instances from the store populated for it: values for a Property, per-instance objects for a
    // Relationship or a `ListRelationship`. A declaration keyed by the `datasetId` each record
    // renders gives several instances once its records named several datasets, a relationship's
    // objects being the content of each, so it reads them from the values as a Property does.
    let declaration = match instances {
        AttributeInstances::Single(_) if matches!(values.get(name.as_str()), Some(ResolvedAttribute::Instances(_))) => {
            return build_multi_instance_attribute(name, instances, values, metadata, cache, losses);
        }
        AttributeInstances::Single(declaration) => declaration.as_ref(),
        AttributeInstances::Multiple(declarations) => {
            return match declarations.first() {
                AttributeDeclaration::Relationship(_) if !instances.is_keyed_by_dataset_id() => {
                    build_multi_instance_relationship(name, declarations, instance_relationships, metadata, cache, losses)
                }
                AttributeDeclaration::ListRelationship(_) if !instances.is_keyed_by_dataset_id() => {
                    build_multi_instance_list_relationship(name, declarations, instance_relationships, metadata, cache, losses)
                }
                AttributeDeclaration::Relationship(_)
                | AttributeDeclaration::ListRelationship(_)
                | AttributeDeclaration::Property(_)
                | AttributeDeclaration::GeoProperty(_)
                | AttributeDeclaration::LanguageProperty(_)
                | AttributeDeclaration::VocabProperty(_)
                | AttributeDeclaration::ListProperty(_)
                | AttributeDeclaration::JsonProperty(_) => build_multi_instance_attribute(name, instances, values, metadata, cache, losses),
            };
        }
    };
    let key = name.as_str();
    match declaration {
        AttributeDeclaration::Property(_) => {
            let value = take_value(values, key)?;
            Some(build_property(value, property_metadata(name, declaration, metadata, cache, losses)?))
        }
        AttributeDeclaration::GeoProperty(_) => {
            // Extraction leaves a GeoProperty's value as the geometry it typed under the declaration's
            // own `geometry` policy, or no value at all, so there is nothing to parse here.
            let geometry = take_value(values, key)?.into_geometry()?;
            Some(build_geo_property(geometry, property_metadata(name, declaration, metadata, cache, losses)?))
        }
        AttributeDeclaration::VocabProperty(_) => {
            let vocab = take_vocab(values, key)?;
            Some(build_vocab_property(vocab, property_metadata(name, declaration, metadata, cache, losses)?))
        }
        AttributeDeclaration::ListProperty(_) => {
            let value = take_value(values, key)?;
            Some(build_list_property(value, property_metadata(name, declaration, metadata, cache, losses)?))
        }
        AttributeDeclaration::JsonProperty(_) => {
            let payload = take_json(values, key)?;
            Some(build_json_property(payload, property_metadata(name, declaration, metadata, cache, losses)?))
        }
        AttributeDeclaration::LanguageProperty(_) => {
            let language_map = take_language_map(values, key)?;
            Some(build_language_property(
                language_map,
                property_metadata(name, declaration, metadata, cache, losses)?,
            ))
        }
        AttributeDeclaration::Relationship(_) | AttributeDeclaration::ListRelationship(_) if declaration.is_keyed_by_dataset_id() => {
            build_keyed_relationship(name, declaration, values, metadata, cache, losses)
        }
        AttributeDeclaration::Relationship(relationship) => build_single_relationship(name, relationship, relationships, metadata, cache, losses),
        AttributeDeclaration::ListRelationship(list) => {
            build_list_relationship_attribute(name, list.object_type().as_ref(), relationships, metadata, cache, losses)
        }
    }
}

/// Resolves the metadata of a single-instance Property-family attribute, with the `valueType` its
/// declaration names, or `None` when its `datasetId` is no URI and the attribute is lost.
fn property_metadata(
    name: &NameBuf,
    declaration: &AttributeDeclaration<Compiled>,
    metadata: Option<&EntityMetadata>,
    cache: &mut QualifierCache<'_>,
    losses: EntityLosses<'_>,
) -> Option<MetadataSummary> {
    // The declaration answers for every entity it produces, so each attribute takes its own copy of
    // the datatype it names.
    transform_metadata(metadata, name, None, cache, losses).map(|summary| summary.with_value_type(declaration.value_type().cloned()))
}

/// Takes the single content a single-instance declaration resolved to.
///
/// The extractor resolves a declaration without `instances` to a single content, so an instance
/// list has no single value to give and yields no attribute.
fn take_content(values: &mut AttributeValues, key: &str) -> Option<AttributeContent> {
    match values.swap_remove(key)? {
        ResolvedAttribute::Single(content) => Some(content),
        ResolvedAttribute::Instances(_) => None,
    }
}

/// Takes the NGSI-LD Value a single-instance Property-family declaration resolved to.
fn take_value(values: &mut AttributeValues, key: &str) -> Option<Value> {
    match take_content(values, key)? {
        AttributeContent::Value(value) => Some(value),
        AttributeContent::Json(_) | AttributeContent::Vocab(_) | AttributeContent::Language(_) => None,
    }
}

/// Takes the raw JSON a single-instance `JsonProperty` declaration resolved to.
fn take_json(values: &mut AttributeValues, key: &str) -> Option<JsonPayload> {
    match take_content(values, key)? {
        AttributeContent::Json(payload) => Some(payload),
        AttributeContent::Value(_) | AttributeContent::Vocab(_) | AttributeContent::Language(_) => None,
    }
}

/// Takes the vocabulary values a single-instance `VocabProperty` declaration resolved to.
fn take_vocab(values: &mut AttributeValues, key: &str) -> Option<Vec1<VocabTerm>> {
    match take_content(values, key)? {
        AttributeContent::Vocab(vocab) => Some(vocab),
        AttributeContent::Value(_) | AttributeContent::Json(_) | AttributeContent::Language(_) => None,
    }
}

/// Takes the `languageMap` a single-instance `LanguageProperty` declaration resolved to.
fn take_language_map(values: &mut AttributeValues, key: &str) -> Option<LanguageMap> {
    match take_content(values, key)? {
        AttributeContent::Language(language_map) => Some(language_map),
        AttributeContent::Value(_) | AttributeContent::Json(_) | AttributeContent::Vocab(_) => None,
    }
}
