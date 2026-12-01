use crate::{
    attribute_builder::build_sub_attribute,
    distinct_instances::{distinct_instances, renders_datasets},
    entity_losses::EntityLosses,
    metadata::{MetadataSummary, transform_metadata},
    qualifier_cache::QualifierCache,
};
use cassiopeia_ir::{
    attribute_content::AttributeContent,
    entity::AttributeValues,
    instance_index::InstanceIndex,
    metadata::EntityMetadata,
    resolved_attribute::ResolvedAttribute,
    resolved_instance::ResolvedInstance,
};
use cassiopeia_mapping::document::{attribute_declaration::AttributeDeclaration, attribute_instances::AttributeInstances, template_form::Compiled};
use cassiopeia_ngsi_ld::entity::{
    attribute::{NgsiLdAttribute, NgsiLdAttributeKind, NgsiLdAttributeWrapper},
    attribute_path::AttributePath,
    entity_types::EntityTypes,
    name::NameBuf,
};

/// Builds an attribute as several instances that differ by `datasetId`.
///
/// The resolved attribute holds one entry per instance, each naming the declaration it was resolved
/// through: one per declared instance, or, for a declaration keyed by the `datasetId` each record
/// renders, one per `datasetId` its records named. Each entry with content becomes its own attribute
/// instance carrying the per-instance metadata at the same index (its `datasetId` and the shared
/// qualifiers), the `valueType` its declaration names for a Property-family instance, and the
/// `objectType` it names for a relationship one, whose content is its objects. An entry without
/// content is a missing instance and contributes nothing, so a model that reports no value for this
/// record simply has no instance (ETSI GS CIM 009 v1.9.1 clause 4.5.5). An entry whose `datasetId` is
/// no URI is dropped too, since written without it, it would be the default instance (clause
/// 4.5.5.1). When no instance survives, the attribute is omitted.
pub(crate) fn build_multi_instance_attribute(
    name: &NameBuf,
    instances: &AttributeInstances<Compiled>,
    values: &mut AttributeValues,
    metadata: Option<&EntityMetadata>,
    cache: &mut QualifierCache<'_>,
    losses: EntityLosses<'_>,
) -> Option<NgsiLdAttributeWrapper> {
    let items = match values.swap_remove(name.as_str())? {
        ResolvedAttribute::Instances(items) => items,
        ResolvedAttribute::Single(content) => vec![ResolvedInstance::new(InstanceIndex::from(0), Some(content))],
    };

    let kind = instances.first().kind();
    let declared = instances.declarations();
    let built = items
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let (declaration, content) = item.into_parts();
            let content = content?;
            let meta = transform_metadata(metadata, name, Some(index), cache, losses)?;
            // Each instance takes its own copy of the datatype and the object types its declaration
            // names: the declaration answers for every entity and every instance it produces.
            let declaration = declared.get(usize::from(declaration));
            let value_type = declaration.and_then(AttributeDeclaration::value_type).cloned();
            let object_type = declaration.and_then(AttributeDeclaration::object_type).cloned();
            build_instance(kind, content, object_type, meta.with_value_type(value_type))
        })
        .collect::<Vec<NgsiLdAttribute>>();

    let built = if renders_datasets(declared) {
        // The path owns its name, and is built only for a duplicate instance.
        distinct_instances(&|| AttributePath::top_level(name.clone()), built, losses)
    } else {
        built
    };
    if built.is_empty() { None } else { Some(NgsiLdAttributeWrapper::Multi(built)) }
}

/// Builds one attribute instance from its content and metadata.
///
/// This is one instance of a multi-instance attribute, so it unwraps the single occurrence
/// [`build_sub_attribute`] produces for the kind. A relationship's content is its objects, and
/// `object_type` names the types of the entities they name; a Property-family instance has no
/// relationship target, so none is passed for it. Content the kind's builder rejects yields none.
fn build_instance(kind: NgsiLdAttributeKind, content: AttributeContent, object_type: Option<EntityTypes>, meta: MetadataSummary) -> Option<NgsiLdAttribute> {
    match build_sub_attribute(kind, content, object_type, meta)? {
        NgsiLdAttributeWrapper::Single(attr) => Some(*attr),
        NgsiLdAttributeWrapper::Multi(_) => None,
    }
}
