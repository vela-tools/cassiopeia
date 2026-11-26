use crate::{
    attribute_builder::build_sub_attribute,
    distinct_instances::{distinct_instances, renders_datasets},
    metadata::{MetadataSummary, transform_metadata},
    qualifier_cache::QualifierCache,
    qualifier_losses::QualifierLosses,
};
use cassiopeia_ir::{attribute_content::AttributeContent, entity::AttributeValues, metadata::EntityMetadata, resolved_attribute::ResolvedAttribute};
use cassiopeia_mapping::document::{attribute_declaration::AttributeDeclaration, attribute_instances::AttributeInstances, template_form::Compiled};
use cassiopeia_ngsi_ld::entity::{
    attribute::{NgsiLdAttribute, NgsiLdAttributeKind, NgsiLdAttributeWrapper},
    attribute_path::AttributePath,
    name::NameBuf,
};

/// Builds a Property-family attribute as several instances that differ by `datasetId`.
///
/// The resolved attribute holds one entry per declared instance; each present entry becomes its own
/// attribute instance carrying the per-instance metadata at the same index (its `datasetId` and the
/// shared qualifiers) and the `valueType` its own declaration names. An absent
/// entry is a missing instance and contributes nothing, so a model that reports no value for this
/// record simply has no instance (ETSI GS CIM 009 v1.9.1 clause 4.5.5). An entry whose `datasetId`
/// is no URI is dropped too, since written without it, it would be the default instance (clause
/// 4.5.5.1). When no instance survives, the attribute is omitted.
pub(crate) fn build_multi_instance_attribute(
    name: &NameBuf,
    instances: &AttributeInstances<Compiled>,
    values: &mut AttributeValues,
    metadata: Option<&EntityMetadata>,
    cache: &mut QualifierCache<'_>,
    losses: &QualifierLosses,
) -> Option<NgsiLdAttributeWrapper> {
    let items = match values.swap_remove(name.as_str())? {
        ResolvedAttribute::Instances(items) => items,
        ResolvedAttribute::Single(content) => vec![Some(content)],
    };

    let kind = instances.first().kind();
    let declared = instances.declarations();
    let built = items
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let content = item?;
            let meta = transform_metadata(metadata, name, Some(index), cache, losses)?;
            // Each instance takes its own copy of the datatype its declaration names: the
            // declaration answers for every entity it produces.
            let value_type = declared.get(index).and_then(AttributeDeclaration::value_type).cloned();
            build_property_instance(kind, content, meta.with_value_type(value_type))
        })
        .collect::<Vec<NgsiLdAttribute>>();

    let built = if renders_datasets(declared) {
        distinct_instances(&|| AttributePath::top_level(name.clone()), built, losses)
    } else {
        built
    };
    if built.is_empty() { None } else { Some(NgsiLdAttributeWrapper::Multi(built)) }
}

/// Builds one Property-family attribute instance from its content and metadata.
///
/// This is one instance of a multi-instance attribute, so it unwraps the single occurrence
/// [`build_sub_attribute`] produces for a Property-family kind. A relationship kind (which uses a
/// `ListRelationship` for multiple objects) or content the kind's builder rejects yields none.
fn build_property_instance(kind: NgsiLdAttributeKind, content: AttributeContent, meta: MetadataSummary) -> Option<NgsiLdAttribute> {
    // A Property-family instance has no relationship target, so no object type is passed.
    match build_sub_attribute(kind, content, None, meta)? {
        NgsiLdAttributeWrapper::Single(attr) => Some(*attr),
        NgsiLdAttributeWrapper::Multi(_) => None,
    }
}
