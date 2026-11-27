use crate::{
    compiled::compiled_scope::CompiledScope,
    dataset_keyed_declaration::{DatasetKeyedDeclaration, DatasetKeyedIndex},
    document::{
        attribute_instances::AttributeInstances,
        dataset_id_declaration::DatasetIdDeclaration,
        each_declaration::EachDeclaration,
        entity_label::EntityLabel,
        template_form::Compiled,
        v4_declarer::V4Declarer,
    },
    instance_key::InstanceKey,
    observation_plan::ObservationPlan,
    rendered_observations::{RenderedInstance, RenderedObservations},
    source_reads::SourceReads,
    template::{
        CompiledTemplate,
        binding_reads::BindingReads,
        resolver::TemplateResolver,
        template_input::TemplateInput,
        uri::compiled_uri_template::CompiledUriTemplate,
    },
};
use cassiopeia_ngsi_ld::{
    data_models::DataModels,
    entity::{entity_types::EntityTypes, name::NameBuf},
};
use getset::Getters;
use indexmap::IndexMap;
use typed_builder::TypedBuilder;

/// One entity template with every template compiled, and what compiling it computed once: how its
/// records are ranked, the source keys its templates read, and whether it declares a nested
/// relationship. Every pipeline stage reads it, and nothing in it is filled in later.
#[derive(Debug, Clone, Getters, TypedBuilder)]
#[builder(builder_method(vis = "pub(crate)"), builder_type(vis = "pub(crate)"), build_method(vis = "pub(crate)"))]
#[getset(get = "pub")]
pub struct CompiledEntityTemplate {
    /// The label the document declares the template under.
    label: EntityLabel,
    /// The URI template the entity's `id` is rendered from.
    id: CompiledUriTemplate,
    /// The entity's type or types, written exactly as declared.
    entity_type: EntityTypes,
    /// The Smart Data Models the entity follows, in declaration order, which select its schemas and
    /// `@context`; a custom type follows none.
    data_models: DataModels,
    /// The `scope`.
    scope: Option<CompiledScope>,
    /// The entity `expiresAt` template.
    expires_at: Option<CompiledTemplate>,
    /// The list the template produces one entity per item of.
    each: Option<EachDeclaration<Compiled>>,
    /// The relationship that declared this template as its mapping format v4 `syntheticEntity`.
    ///
    /// Exists for mapping format v4 only, and is removed with it.
    declarer: Option<V4Declarer<Compiled>>,
    /// The attributes, in declaration order.
    attributes: IndexMap<NameBuf, AttributeInstances<Compiled>>,
    /// How the template's records are ranked when several resolve to one entity.
    observation_plan: ObservationPlan,
    /// The top-level source keys the template's own templates read, and those its declaring
    /// relationship reads on its behalf.
    source_reads: SourceReads,
    /// What the templates resolved once the entity's records are merged read of `ids` and `item`,
    /// which each record keeps for them.
    binding_reads: BindingReads,
    /// Whether any attribute declares a nested Relationship or `ListRelationship` sub-attribute,
    /// so the expander renders nested objects only for a template that has some (ETSI GS CIM 009
    /// v1.9.1 clause 4.5.2.2 with 4.5.3).
    has_nested_relationships: bool,
}

impl CompiledEntityTemplate {
    /// Whether the template's records are ranked by an `observedAt` rather than merged.
    #[must_use]
    pub const fn is_temporal(&self) -> bool {
        self.observation_plan.is_temporal()
    }

    /// Renders what one record of the template is ranked by, read as `input`: every distinct
    /// `observedAt` template once, and the instance each declaration keyed by `datasetId` names.
    #[must_use]
    pub fn observe(&self, resolver: &TemplateResolver, input: TemplateInput<'_>) -> RenderedObservations {
        let instances = self
            .observation_plan
            .keyed()
            .iter()
            .enumerate()
            .filter_map(|(index, keyed)| {
                let template = self.dataset_id_template(keyed)?;
                let key = InstanceKey::of_rendered(resolver.resolve_uri_text(template, input));
                Some(RenderedInstance::new(DatasetKeyedIndex::new(index), keyed.observed_at(), key))
            })
            .collect();
        RenderedObservations::new(self.observation_plan.observe(resolver, input), instances)
    }

    /// The `datasetId` URI template of the declaration `keyed` names, which the plan keys by it.
    fn dataset_id_template(&self, keyed: &DatasetKeyedDeclaration) -> Option<&CompiledUriTemplate> {
        let (_, instances) = self.attributes.get_index(keyed.attribute())?;
        match instances.declarations().get(keyed.declaration())?.qualifiers().dataset_id() {
            Some(DatasetIdDeclaration::Uri(template)) => Some(template),
            Some(DatasetIdDeclaration::DefaultInstance | DatasetIdDeclaration::V4(_)) | None => None,
        }
    }

    /// Adds to the template's reads what a relationship of another template reads on its behalf.
    pub(crate) fn absorb_reads(&mut self, reads: SourceReads) {
        self.source_reads.absorb(reads);
    }
}
