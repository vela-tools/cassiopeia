use cassiopeia_ir::attribute_metadata::AttributeMetadata;
use cassiopeia_mapping::document::{attribute_declaration::AttributeDeclaration, template_form::Compiled};

/// An instance of a multi-attribute already resolved for the record, whose metadata a later
/// instance reuses for each qualifier and sub-attribute it declares exactly alike.
///
/// A mapping format v4 attribute's shared `properties` are carried by each of its instances, and v4
/// resolves them once per record, so each value they lose is counted once. A declaration resolves
/// alike against the same record, so reusing what an identical one resolved changes no value and
/// keeps that count.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EarlierInstance<'a> {
    /// How the instance is declared.
    pub(crate) declaration: &'a AttributeDeclaration<Compiled>,
    /// What its qualifiers and sub-attributes resolved to.
    pub(crate) metadata: &'a AttributeMetadata,
}
