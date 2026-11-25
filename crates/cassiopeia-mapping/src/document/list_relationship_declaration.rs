use crate::document::{
    attribute_declaration::SubAttributes,
    object_list_declaration::ObjectListDeclaration,
    qualifiers::Qualifiers,
    template_form::TemplateForm,
};
use cassiopeia_ngsi_ld::entity::entity_types::EntityTypes;
use derive_where::derive_where;
use getset::Getters;
use typed_builder::TypedBuilder;

/// A `ListRelationship` (ETSI GS CIM 009 v1.9.1 Table 5.2.37-1).
#[derive_where(Debug, Clone, PartialEq)]
#[derive(Getters, TypedBuilder)]
#[getset(get = "pub")]
pub struct ListRelationshipDeclaration<F: TemplateForm> {
    /// What the objects are rendered from; a record for which none renders has no link.
    object_list: ObjectListDeclaration<F>,
    /// The type or types of the entities the objects name, written as `objectType` when declared.
    #[builder(default)]
    object_type: Option<EntityTypes>,
    /// The `datasetId`, `observedAt` and `expiresAt` of the link.
    #[builder(default)]
    qualifiers: Qualifiers<F>,
    /// The sub-attributes, each an attribute of its own.
    #[builder(default)]
    sub_attributes: SubAttributes<F>,
}
