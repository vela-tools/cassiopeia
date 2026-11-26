use crate::{
    document::{
        attribute_instances::AttributeInstances,
        each_declaration::EachDeclaration,
        scope_declaration::ScopeDeclaration,
        template_form::Written,
        v4_declarer::V4Declarer,
    },
    template::{TemplateSource, uri::uri_template::UriTemplate},
};
use cassiopeia_ngsi_ld::{
    data_models::DataModels,
    entity::{entity_types::EntityTypes, name::NameBuf},
};
use getset::Getters;
use indexmap::IndexMap;
use typed_builder::TypedBuilder;

/// One normalized NGSI-LD entity with templates in its value positions (ETSI GS CIM 009 v1.9.1
/// clause 4.5.1): the entities every record produces of it.
#[derive(Debug, Clone, PartialEq, Getters, TypedBuilder)]
#[getset(get = "pub")]
pub struct EntityTemplate {
    /// The URI template the entity's `id` is rendered from; a record for which it renders nothing
    /// produces no entity of this template.
    id: UriTemplate,
    /// The entity's type or types, written exactly as declared (clauses 4.5.1 and 4.16).
    entity_type: EntityTypes,
    /// The Smart Data Models the entity follows, in declaration order, which select its schemas and
    /// `@context`; a custom type follows none.
    #[builder(default)]
    data_models: DataModels,
    /// The `scope` (clause 4.18).
    #[builder(default)]
    scope: Option<ScopeDeclaration>,
    /// The entity `expiresAt` template, read as a `DateTime` (clause 4.22).
    #[builder(default)]
    expires_at: Option<TemplateSource>,
    /// The list the template produces one entity per item of.
    #[builder(default)]
    each: Option<EachDeclaration<Written>>,
    /// The relationship that declared this template as its mapping format v4 `syntheticEntity`.
    ///
    /// Exists for mapping format v4 only, and is removed with it.
    #[builder(default)]
    declarer: Option<V4Declarer<Written>>,
    /// The attributes, in declaration order.
    #[builder(default)]
    attributes: IndexMap<NameBuf, AttributeInstances<Written>>,
}
