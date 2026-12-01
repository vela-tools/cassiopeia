use crate::{
    attribute_builder::{build_list_relationship, build_relationship, build_sub_attribute, list_relationship_instance, relationship_instance},
    distinct_instances::{distinct_instances, renders_datasets},
    entity_losses::EntityLosses,
    metadata::transform_metadata,
    qualifier_cache::QualifierCache,
};
use cassiopeia_ir::{
    attribute_content::AttributeContent,
    entity::AttributeValues,
    metadata::EntityMetadata,
    relationships::{InstanceRelationships, Relationships},
    resolved_attribute::ResolvedAttribute,
};
use cassiopeia_mapping::document::{
    attribute_declaration::AttributeDeclaration,
    relationship_declaration::RelationshipDeclaration,
    relationship_objects::RelationshipObjects,
    template_form::Compiled,
};
use cassiopeia_ngsi_ld::entity::{
    attribute::{NgsiLdAttribute, NgsiLdAttributeWrapper},
    attribute_path::AttributePath,
    entity_types::EntityTypes,
    name::NameBuf,
    ngsi_ld_uri::NgsiLdUri,
};
use vec1::Vec1;

/// Builds a Relationship from its target URIs, if any, and unless its `datasetId` is no URI: the
/// first target when one object template is declared, every target, in the order it was first read,
/// when several are (ETSI GS CIM 009 v1.9.1 Table 5.2.6-1).
pub(crate) fn build_single_relationship(
    name: &NameBuf,
    declared: &RelationshipDeclaration<Compiled>,
    relationships: &mut Relationships,
    metadata: Option<&EntityMetadata>,
    cache: &mut QualifierCache<'_>,
    losses: EntityLosses<'_>,
) -> Option<NgsiLdAttributeWrapper> {
    let objects = written_objects(declared.object(), relationships.swap_remove(name.as_str())?)?;
    let meta = transform_metadata(metadata, name, None, cache, losses)?;

    // The declaration answers for every entity it produces, so each attribute takes its own copy of
    // the object types it names.
    Some(build_relationship(objects, declared.object_type().clone(), meta))
}

/// Builds the one instance a `Relationship` or `ListRelationship` keyed by the `datasetId` each
/// record renders gives when its records named one dataset (ETSI GS CIM 009 v1.9.1 clause 4.5.5), from
/// the objects the extractor resolved for it, unless its `datasetId` is no URI.
///
/// Such a relationship's objects were minted per dataset and read back as the content of its
/// instance, as a Property's value is, so they travel with the values rather than with the
/// relationships; several datasets are built by [`build_multi_instance_attribute`].
///
/// [`build_multi_instance_attribute`]: crate::property_instances::build_multi_instance_attribute
pub(crate) fn build_keyed_relationship(
    name: &NameBuf,
    declaration: &AttributeDeclaration<Compiled>,
    values: &mut AttributeValues,
    metadata: Option<&EntityMetadata>,
    cache: &mut QualifierCache<'_>,
    losses: EntityLosses<'_>,
) -> Option<NgsiLdAttributeWrapper> {
    let ResolvedAttribute::Single(content @ AttributeContent::Value(_)) = values.swap_remove(name.as_str())? else {
        return None;
    };
    let meta = transform_metadata(metadata, name, None, cache, losses)?;

    // The declaration answers for every entity it produces, so each attribute takes its own copy of
    // the object types it names.
    build_sub_attribute(declaration.kind(), content, declaration.object_type().cloned(), meta)
}

/// The objects a Relationship declaring `declared` writes of the `targets` its records gave, or
/// `None` when they gave none.
fn written_objects(declared: &RelationshipObjects<Compiled>, targets: Vec<NgsiLdUri>) -> Option<Vec1<NgsiLdUri>> {
    match declared {
        RelationshipObjects::One(_) => targets.into_iter().next().map(Vec1::new),
        RelationshipObjects::List(_) => Vec1::try_from_vec(targets).ok(),
    }
}

/// Builds a single `ListRelationship` over every target URI, carrying the attribute's shared
/// qualifiers and any sub-attributes qualifying the list as a whole (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.2.2), unless its `datasetId` is no URI.
///
/// Several `datasetId`-tagged list-relationship instances are declared with `instances` and built by
/// [`build_multi_instance_list_relationship`]; a plain `ListRelationship` therefore always resolves to
/// one instance here.
pub(crate) fn build_list_relationship_attribute(
    name: &NameBuf,
    object_type: Option<&EntityTypes>,
    relationships: &mut Relationships,
    metadata: Option<&EntityMetadata>,
    cache: &mut QualifierCache<'_>,
    losses: EntityLosses<'_>,
) -> Option<NgsiLdAttributeWrapper> {
    let objects = relationships.swap_remove(name.as_str())?;
    if objects.is_empty() {
        return None;
    }
    let meta = transform_metadata(metadata, name, None, cache, losses)?;

    // The declaration answers for every entity it produces, so each attribute takes its own copy of
    // the object types it names.
    Some(build_list_relationship(objects, object_type.cloned(), meta))
}

/// Builds a multi-attribute Relationship: one `Relationship` instance per `datasetId`, each with its
/// own object (ETSI GS CIM 009 v1.9.1 clause 4.5.5).
///
/// Each instance's object was minted under the instance's declaration index, and the extractor
/// recorded the instance's metadata at that same index, so an instance whose source named no target
/// is simply absent and every other instance still meets its own `datasetId`. Each instance writes
/// the objects its own declaration says, as a plain Relationship does. An instance whose `datasetId`
/// is no URI is dropped, since written without it, it would be the default instance (clause
/// 4.5.5.1). When no instance survives, the attribute is omitted.
///
/// Only an attribute none of whose declarations is keyed by the `datasetId` each record renders is
/// built here: the objects of one that is are the content of its instances, and
/// [`build_multi_instance_attribute`](crate::property_instances::build_multi_instance_attribute)
/// builds it.
pub(crate) fn build_multi_instance_relationship(
    name: &NameBuf,
    declarations: &[AttributeDeclaration<Compiled>],
    instance_relationships: &mut InstanceRelationships,
    metadata: Option<&EntityMetadata>,
    cache: &mut QualifierCache<'_>,
    losses: EntityLosses<'_>,
) -> Option<NgsiLdAttributeWrapper> {
    let per_instance = instance_relationships.swap_remove(name.as_str())?;
    let instances = per_instance
        .into_iter()
        .filter_map(|(index, targets)| {
            let AttributeDeclaration::Relationship(declared) = declarations.get(usize::from(index))? else {
                return None;
            };
            let objects = written_objects(declared.object(), targets)?;
            let meta = transform_metadata(metadata, name, Some(usize::from(index)), cache, losses)?;
            // The declaration answers for every entity it produces, so each instance takes its own copy
            // of the object types it names.
            Some(relationship_instance(objects, declared.object_type().clone(), meta))
        })
        .collect::<Vec<NgsiLdAttribute>>();
    let instances = if renders_datasets(declarations) {
        // The path owns its name, and is built only for a duplicate instance.
        distinct_instances(&|| AttributePath::top_level(name.clone()), instances, losses)
    } else {
        instances
    };

    if instances.is_empty() {
        None
    } else {
        Some(NgsiLdAttributeWrapper::Multi(instances))
    }
}

/// Builds a multi-attribute `ListRelationship`: one `ListRelationship` instance per `datasetId`, each
/// with its own `objectList` (ETSI GS CIM 009 v1.9.1 clause 4.5.5, EXAMPLE 19).
///
/// Each instance's objects were minted under the instance's declaration index, and the extractor
/// recorded the instance's metadata at that same index, so an instance that minted no object is
/// simply absent and every other instance still meets its own `datasetId`. An instance whose
/// `datasetId` is no URI is dropped, since written without it, it would be the default instance
/// (clause 4.5.5.1). When no instance survives, the attribute is omitted.
///
/// Only an attribute none of whose declarations is keyed by the `datasetId` each record renders is
/// built here, as [`build_multi_instance_relationship`] builds a `Relationship`.
pub(crate) fn build_multi_instance_list_relationship(
    name: &NameBuf,
    declarations: &[AttributeDeclaration<Compiled>],
    instance_relationships: &mut InstanceRelationships,
    metadata: Option<&EntityMetadata>,
    cache: &mut QualifierCache<'_>,
    losses: EntityLosses<'_>,
) -> Option<NgsiLdAttributeWrapper> {
    let per_instance = instance_relationships.swap_remove(name.as_str())?;
    let instances = per_instance
        .into_iter()
        .filter(|(_, object_list)| !object_list.is_empty())
        .filter_map(|(index, object_list)| {
            let AttributeDeclaration::ListRelationship(declared) = declarations.get(usize::from(index))? else {
                return None;
            };
            let meta = transform_metadata(metadata, name, Some(usize::from(index)), cache, losses)?;
            // The declaration answers for every entity it produces, so each instance takes its own copy
            // of the object types it names.
            Some(list_relationship_instance(object_list, declared.object_type().clone(), meta))
        })
        .collect::<Vec<NgsiLdAttribute>>();
    let instances = if renders_datasets(declarations) {
        // The path owns its name, and is built only for a duplicate instance.
        distinct_instances(&|| AttributePath::top_level(name.clone()), instances, losses)
    } else {
        instances
    };

    if instances.is_empty() {
        None
    } else {
        Some(NgsiLdAttributeWrapper::Multi(instances))
    }
}
