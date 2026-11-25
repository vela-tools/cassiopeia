use crate::document::{attribute_declaration::SubAttributes, qualifiers::Qualifiers, template_form::TemplateForm};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use derive_where::derive_where;
use getset::Getters;
use typed_builder::TypedBuilder;

/// A `Relationship` (ETSI GS CIM 009 v1.9.1 Table 5.2.6-1).
#[derive_where(Debug, Clone, PartialEq)]
#[derive(Getters, TypedBuilder)]
#[getset(get = "pub")]
pub struct RelationshipDeclaration<F: TemplateForm> {
    /// The URI template the object is rendered from; a record for which it renders nothing has no
    /// link.
    object: F::Uri,
    /// The type of the entity the object names, written as `objectType` when declared.
    #[builder(default)]
    object_type: Option<NameBuf>,
    /// The `datasetId`, `observedAt` and `expiresAt` of the link.
    #[builder(default)]
    qualifiers: Qualifiers<F>,
    /// The sub-attributes, each an attribute of its own.
    #[builder(default)]
    sub_attributes: SubAttributes<F>,
}
