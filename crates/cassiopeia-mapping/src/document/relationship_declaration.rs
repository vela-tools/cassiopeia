use crate::document::{attribute_declaration::SubAttributes, qualifiers::Qualifiers, relationship_objects::RelationshipObjects, template_form::TemplateForm};
use cassiopeia_ngsi_ld::entity::entity_types::EntityTypes;
use derive_where::derive_where;
use getset::Getters;
use typed_builder::TypedBuilder;

/// A `Relationship` (ETSI GS CIM 009 v1.9.1 Table 5.2.6-1).
#[derive_where(Debug, Clone, PartialEq)]
#[derive(Getters, TypedBuilder)]
#[getset(get = "pub")]
pub struct RelationshipDeclaration<F: TemplateForm> {
    /// The URI templates the objects are rendered from; a record for which none renders has no
    /// link.
    object: RelationshipObjects<F>,
    /// The type or types of the entity the object names, written as `objectType` when declared.
    #[builder(default)]
    object_type: Option<EntityTypes>,
    /// The `datasetId`, `observedAt` and `expiresAt` of the link.
    #[builder(default)]
    qualifiers: Qualifiers<F>,
    /// The sub-attributes, each an attribute of its own.
    #[builder(default)]
    sub_attributes: SubAttributes<F>,
}
