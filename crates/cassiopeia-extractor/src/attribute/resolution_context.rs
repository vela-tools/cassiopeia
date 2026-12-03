use crate::{attribute::instance_selection::InstanceSelection, dropped_attributes::DroppedAttributes};
use cassiopeia_ir::{entity_relationships::EntityRelationships, entity_site::EntitySite, metadata::EntityMetadata, sited::Sited};
use cassiopeia_mapping::{
    declaration_trail::DeclarationTrail,
    template::{resolver::TemplateResolver, template_input::TemplateInput},
};
use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf, ngsi_ld_uri::NgsiLdUri};
use serde_json::Value as JsonValue;

/// The guard depth for nested attribute resolution. A mapping nested past this is treated as
/// self-referential rather than legitimately deep.
const RECURSION_LIMIT: usize = 50;

/// The state threaded through one entity's attribute resolution.
///
/// A context borrows the source record with its run variables, the shared template resolver, and
/// the entity's already-minted relationship objects (top-level, nested, and per instance). It
/// optionally borrows a metadata sink; child contexts, spawned for nested declarations, never collect
/// metadata of their own.
///
/// The batch's loss sinks are borrowed shared rather than mutably, and every child context carries
/// the same ones: a nested declaration can be refused as readily as a top-level one, and a batch
/// resolves across a Rayon pool, neither of which a `&mut` sink could cross.
pub(crate) struct ResolutionContext<'a> {
    /// The source record the entity was built from, with the run variables it is read with.
    pub(crate) input: TemplateInput<'a>,
    /// The compiled-template resolver shared across the extraction stage.
    pub(crate) resolver: &'a TemplateResolver,
    /// Relationship objects already minted for this entity. Its nested objects are `None` when the
    /// entity has none, so the nested-relationship lookup is skipped entirely (ETSI GS CIM 009 v1.9.1
    /// clause 4.5.2.2 with 4.5.3).
    pub(crate) relationships: &'a EntityRelationships,
    /// Where a refused conversion, and a null left out of a value, is recorded, shared by every
    /// context of the batch.
    pub(crate) dropped: &'a DroppedAttributes,
    /// The entity being resolved, which a template failure that costs one item's instance is
    /// recorded against.
    pub(crate) entity: &'a NgsiLdUri,
    /// The entity of a mapping format v5 document the declarations resolved here belong to, which a
    /// loss names them beneath, or `None` for a mapping format v4 document.
    pub(crate) site: Option<&'a EntitySite>,
    /// How deep into nested attribute declarations this context sits.
    pub(crate) depth: usize,
    /// The declarations holding the ones this context resolves, or `None` at the top level, so a
    /// loss met beneath the top level is named by its whole path.
    pub(crate) owners: Option<&'a DeclarationTrail<'a>>,
    /// Which instances of a top-level attribute declaring them are rendered.
    pub(crate) instances: InstanceSelection<'a>,
    /// Where attribute-level properties are recorded, present only on the root context.
    pub(crate) metadata: Option<&'a mut EntityMetadata>,
}

impl<'a> ResolutionContext<'a> {
    /// Builds the root context for one entity's extraction.
    pub(crate) const fn new(
        input: TemplateInput<'a>,
        resolver: &'a TemplateResolver,
        relationships: &'a EntityRelationships,
        dropped: &'a DroppedAttributes,
        entity: &'a NgsiLdUri,
        site: Option<&'a EntitySite>,
        metadata: Option<&'a mut EntityMetadata>,
    ) -> ResolutionContext<'a> {
        ResolutionContext {
            input,
            resolver,
            relationships,
            dropped,
            entity,
            site,
            depth: 0,
            owners: None,
            instances: InstanceSelection::All,
            metadata,
        }
    }

    /// The same context, rendering only the instances `instances` selects of an attribute that
    /// declares them.
    pub(crate) const fn selecting(self, instances: InstanceSelection<'a>) -> ResolutionContext<'a> {
        ResolutionContext { instances, ..self }
    }

    /// Derives a deeper context over `record`, read with the same run variables, one level down and
    /// collecting no metadata.
    pub(crate) const fn child(&self, record: &'a JsonValue) -> ResolutionContext<'a> {
        ResolutionContext {
            input: self.input.with_record(record),
            resolver: self.resolver,
            relationships: self.relationships,
            dropped: self.dropped,
            entity: self.entity,
            site: self.site,
            depth: self.depth + 1,
            owners: self.owners,
            instances: self.instances,
            metadata: None,
        }
    }

    /// Derives a context at the same depth for resolving the declarations `owner` holds,
    /// collecting no metadata.
    pub(crate) const fn beneath<'b>(&'b self, owner: &'b DeclarationTrail<'b>) -> ResolutionContext<'b> {
        ResolutionContext {
            input: self.input,
            resolver: self.resolver,
            relationships: self.relationships,
            dropped: self.dropped,
            entity: self.entity,
            site: self.site,
            depth: self.depth,
            owners: Some(owner),
            instances: self.instances,
            metadata: None,
        }
    }

    /// Derives a context at the same depth, beneath the same declarations, whose templates read
    /// `item` as the item of a declaration's `each` an instance is rendered for, collecting no
    /// metadata.
    pub(crate) const fn with_item<'b>(&'b self, item: &'b JsonValue) -> ResolutionContext<'b> {
        ResolutionContext {
            input: self.input.with_item(item),
            resolver: self.resolver,
            relationships: self.relationships,
            dropped: self.dropped,
            entity: self.entity,
            site: self.site,
            depth: self.depth,
            owners: self.owners,
            instances: self.instances,
            metadata: None,
        }
    }

    /// The path of the declaration `name`, resolved in this context, named beneath the entity this
    /// context resolves.
    pub(crate) fn path_of(&self, name: &NameBuf) -> Sited<AttributePath> {
        self.sited(DeclarationTrail::path_of(self.owners, name))
    }

    /// The declaration `declaration`, named beneath the entity this context resolves, for a loss to
    /// file it under.
    pub(crate) fn sited<K>(&self, declaration: K) -> Sited<K> {
        // A loss outlives the template and record the site was read from; this runs only for a
        // declaration that lost something.
        Sited::new(self.site.cloned(), declaration)
    }

    /// Whether resolution has recursed past the guard depth.
    pub(crate) const fn recursion_limit_exceeded(&self) -> bool {
        self.depth > RECURSION_LIMIT
    }
}

#[cfg(test)]
mod tests {
    use crate::{attribute::resolution_context::ResolutionContext, dropped_attributes::DroppedAttributes};
    use cassiopeia_ir::entity_relationships::EntityRelationships;
    use cassiopeia_mapping::{
        declaration_trail::{DeclarationTrail, Nesting},
        template::{input_reading::InputReading, runner::TemplateRunner, template_input::TemplateInput},
    };
    use cassiopeia_ngsi_ld::entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).unwrap()
    }

    /// The path a context resolving beneath the declarations `owners` frames names the declaration
    /// `leaf` by.
    fn path_of(owners: Option<&DeclarationTrail<'_>>, leaf: &str) -> String {
        let record = json!({});
        let variables = InputReading::none();
        let resolver = TemplateRunner::new().resolver();
        let relationships = EntityRelationships::default();
        let dropped = DroppedAttributes::new();
        let entity: NgsiLdUri = "urn:ngsi-ld:Station:S1".parse().unwrap();
        let context = ResolutionContext {
            owners,
            ..ResolutionContext::new(
                TemplateInput::new(&record, &variables),
                &resolver,
                &relationships,
                &dropped,
                &entity,
                None,
                None,
            )
        };

        context.path_of(&name(leaf)).to_string()
    }

    #[test]
    fn the_top_level_context_names_a_declaration_alone() {
        assert_eq!(path_of(None, "temperature"), "temperature");
    }

    #[test]
    fn a_context_beneath_an_attribute_names_a_declaration_beneath_it() {
        let temperature = name("temperature");
        let frame = DeclarationTrail::below(&temperature, Nesting::SubAttribute, None);

        assert_eq!(path_of(Some(&frame), "accuracy"), "temperature.accuracy");
    }

    #[test]
    fn a_context_beneath_a_member_names_a_declaration_as_a_member() {
        let reading = name("reading");
        let frame = DeclarationTrail::below(&reading, Nesting::Member, None);

        assert_eq!(path_of(Some(&frame), "origin"), "reading[origin]");
    }

    #[test]
    fn a_context_two_levels_down_names_a_declaration_from_the_top_level_attribute_down() {
        let (temperature, accuracy) = (name("temperature"), name("accuracy"));
        let outer = DeclarationTrail::below(&temperature, Nesting::SubAttribute, None);
        let inner = DeclarationTrail::below(&accuracy, Nesting::SubAttribute, Some(&outer));

        assert_eq!(path_of(Some(&inner), "level"), "temperature.accuracy.level");
    }
}
