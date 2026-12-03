use crate::{
    compiled::compiled_scope::CompiledScope,
    dataset_keyed_declaration::{DatasetKeyedDeclaration, DatasetKeyedIndex, KeyedTime},
    document::{
        attribute_declaration::AttributeDeclaration,
        attribute_instances::AttributeInstances,
        each_declaration::EachDeclaration,
        entity_label::EntityLabel,
        template_form::Compiled,
        v4_declarer::V4Declarer,
    },
    each_items::each_items,
    instance_key::InstanceKey,
    observation_plan::ObservationPlan,
    rendered_observations::{RenderedInstance, RenderedObservations, RenderedTime},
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
    typing::Typing,
    value::omitted_nulls::OmittedNulls,
};
use getset::Getters;
use indexmap::IndexMap;
use std::sync::Arc;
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
    /// The entity's type or types, written exactly as declared, and the Smart Data Models it follows,
    /// in declaration order, which select its schemas and `@context`; a custom type follows none.
    /// Every entity of the template shares it.
    typing: Arc<Typing>,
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
    /// The entity's type or types, written exactly as declared.
    #[must_use]
    pub fn entity_type(&self) -> &EntityTypes {
        self.typing.types()
    }

    /// The Smart Data Models the entity follows, in declaration order; a custom type follows none.
    #[must_use]
    pub fn data_models(&self) -> &DataModels {
        self.typing.models()
    }

    /// Whether the template's records are ranked by an `observedAt` rather than merged.
    #[must_use]
    pub const fn is_temporal(&self) -> bool {
        self.observation_plan.is_temporal()
    }

    /// Renders what one record of the template is ranked by, read as `input`: every distinct
    /// `observedAt` template once, and the instance each declaration keyed by `datasetId` names, or,
    /// for a declaration with `each`, the instance each item names, with the zone the input states
    /// its times are written in.
    #[must_use]
    pub fn observe(&self, resolver: &TemplateResolver, input: TemplateInput<'_>) -> RenderedObservations {
        let mut instances = Vec::new();
        for (index, keyed) in self.observation_plan.keyed().iter().enumerate() {
            let Some(declaration) = self.keyed_declaration(keyed) else {
                continue;
            };
            let keyed_index = DatasetKeyedIndex::new(index);
            match keyed.time() {
                KeyedTime::Record(template) => {
                    if let Some(key) = InstanceKey::named_by(declaration, resolver, input) {
                        instances.push(RenderedInstance::new(keyed_index, *keyed, key, RenderedTime::Record(template)));
                    }
                }
                KeyedTime::Item(template) => {
                    let template = self.observation_plan.item_template(template);
                    // An `each` that fails to render names no instance; the failure is reported where the
                    // declaration's value is resolved.
                    let items = declaration.each().and_then(|items| each_items(resolver, items, input).ok()).unwrap_or_default();
                    for (_, item) in &items {
                        let item_input = input.with_item(item);
                        let Some(key) = InstanceKey::named_by(declaration, resolver, item_input) else {
                            continue;
                        };
                        // A time is read as a time, which holds no null, so the nulls a reading filter
                        // leaves out of it are not counted.
                        let time = template.and_then(|template| resolver.resolve(template.compiled(), item_input, &mut OmittedNulls::default()).ok());
                        instances.push(RenderedInstance::new(keyed_index, *keyed, key, RenderedTime::Item(time)));
                    }
                }
            }
        }
        RenderedObservations::new(self.observation_plan.observe(resolver, input), instances, input.reading().zone().cloned())
    }

    /// The declaration `keyed` names, which the plan keys by the `datasetId` each record renders.
    fn keyed_declaration(&self, keyed: &DatasetKeyedDeclaration) -> Option<&AttributeDeclaration<Compiled>> {
        let (_, instances) = self.attributes.get_index(keyed.attribute())?;
        instances.declarations().get(keyed.declaration())
    }

    /// Adds to the template's reads what a relationship of another template reads on its behalf.
    pub(crate) fn absorb_reads(&mut self, reads: SourceReads) {
        self.source_reads.absorb(reads);
    }
}
