use crate::{
    document::{
        attribute_declaration::AttributeDeclaration,
        attribute_instances::AttributeInstances,
        qualifiers::QualifierDeclaration,
        template_form::Written,
        value_declaration::ValueDeclaration,
        value_part::ValuePart,
    },
    error::{MappingError, Result},
    observation_slot::{AttributeSlots, SlotIndex},
    observed_template::{ObservedTemplate, ObservedTemplateIndex},
    template::{
        TemplateSource,
        error::TemplateError,
        resolver::TemplateResolver,
        runner::TemplateRunner,
        template_input::TemplateInput,
        template_namespaces::TemplateNamespaces,
    },
    template_location::TemplateLocation,
    template_site::TemplateSite,
};
use cassiopeia_ngsi_ld::{entity::name::NameBuf, value::omitted_nulls::OmittedNulls};
use indexmap::IndexMap;
use serde_json::Value as JsonValue;
use smallvec::SmallVec;
use std::{path::Path, result, sync::Arc};

/// What each distinct `observedAt` template of a mapping rendered for one record, in the order of
/// [`ObservationPlan::templates`]. A mapping declares one template in the common case, which the
/// inline capacity keeps off the heap.
pub type RenderedObservations = SmallVec<[result::Result<JsonValue, TemplateError>; 1]>;

/// How a mapping's records are ranked against each other when several resolve to one entity: the
/// distinct `observedAt` templates it declares, and which of them ranks each top-level attribute.
///
/// ETSI GS CIM 009 v1.9.1 clause 4.5.5.3 resolves conflicting instances of an attribute per
/// attribute, keeping the one with the most recent `observedAt`. Each distinct template a top-level
/// attribute or one of its instances carries as its own is therefore a slot of its own, and every
/// attribute it ranks comes from the record where it names the latest instant; an instance's own
/// `observedAt` overrides the attribute's, as its properties overlay the attribute's. Everything else,
/// an attribute without an `observedAt` of its own included, comes from the record observed last
/// over every template the mapping declares, nested ones included.
///
/// A mapping with one distinct template has no slots: every slot would rank by the same instant,
/// with the same tie-break, as the record observed last, so that one record is all a store keeps.
#[derive(Debug, Clone, Default)]
pub struct ObservationPlan {
    /// Every distinct template, in the order the mapping first declares it.
    templates: Vec<ObservedTemplate>,
    /// The template each slot ranks by, slot by slot. Empty unless the mapping declares more than one
    /// distinct template.
    slots: Vec<ObservedTemplateIndex>,
    /// The slots ranking each top-level attribute, by its position among the mapping's attributes.
    /// Empty whenever `slots` is.
    by_attribute: Vec<AttributeSlots>,
}

/// The templates a top-level attribute and its instances carry as their own `observedAt`, before
/// they are numbered as slots.
struct AttributeTemplates {
    /// The template of an attribute that declares no instances.
    declaration: Option<ObservedTemplateIndex>,
    /// The template of each declared instance: its own, or else the attribute's.
    instances: Vec<Option<ObservedTemplateIndex>>,
}

/// The distinct templates met while walking a mapping, with the attribute each declaration reading
/// one qualifies.
#[derive(Default)]
struct TemplateTable {
    entries: Vec<(TemplateSource, Vec<NameBuf>)>,
}

impl TemplateTable {
    /// Notes that an `observedAt` qualifying the top-level attribute `attribute` reads `source`, and
    /// returns the template's index.
    fn note_source(&mut self, attribute: &NameBuf, source: TemplateSource) -> ObservedTemplateIndex {
        let index = if let Some(index) = self.entries.iter().position(|(known, _)| *known == source) {
            index
        } else {
            self.entries.push((source, Vec::new()));
            self.entries.len() - 1
        };
        if let Some((_, attributes)) = self.entries.get_mut(index) {
            // The table owns the name past the walk that borrows the mapping's attributes.
            attributes.push(attribute.clone());
        }
        ObservedTemplateIndex::new(index)
    }

    /// Notes the `observedAt` the qualifier `observed_at`, qualifying the top-level attribute
    /// `attribute`, reads, and returns the template's index, or `None` when it reads none.
    fn note_qualifier(&mut self, attribute: &NameBuf, observed_at: Option<&QualifierDeclaration<Written>>) -> Option<ObservedTemplateIndex> {
        Some(self.note_source(attribute, observed_template(observed_at?.value())?))
    }

    /// Notes every `observedAt` the sub-attributes of `declaration` declare, to any depth, all of
    /// which qualify the top-level attribute `attribute`.
    fn note_sub_attributes(&mut self, attribute: &NameBuf, declaration: &AttributeDeclaration<Written>) {
        for sub in declaration.sub_attributes().values().flat_map(AttributeInstances::declarations) {
            self.note_qualifier(attribute, sub.qualifiers().observed_at().as_ref());
            self.note_sub_attributes(attribute, sub);
        }
    }

    /// Notes every `observedAt` the top-level attribute `name` declares, and returns the templates
    /// its declaration, or each of its instances, carries as its own.
    fn note_declarations(&mut self, name: &NameBuf, instances: &AttributeInstances<Written>) -> AttributeTemplates {
        match instances {
            AttributeInstances::Single(declaration) => {
                let own = self.note_qualifier(name, declaration.qualifiers().observed_at().as_ref());
                self.note_sub_attributes(name, declaration);
                AttributeTemplates {
                    declaration: own,
                    instances: Vec::new(),
                }
            }
            AttributeInstances::Multiple(instances) => {
                let instances = instances
                    .iter()
                    .map(|instance| {
                        let own = self.note_qualifier(name, instance.qualifiers().observed_at().as_ref());
                        self.note_sub_attributes(name, instance);
                        own
                    })
                    .collect();
                AttributeTemplates { declaration: None, instances }
            }
        }
    }
}

/// The template an `observedAt` reads its instant with: its template, or the JSON text of any other
/// value it declares, so an epoch written as a number reads as one; a structured one reads none.
fn observed_template(value: &ValueDeclaration<Written>) -> Option<TemplateSource> {
    match value {
        ValueDeclaration::Template(template) => Some(template.clone()),
        ValueDeclaration::Literal(literal) => Some(TemplateSource::new(literal.to_string())),
        ValueDeclaration::Parts(parts) => {
            let parts = parts
                .iter()
                .map(|part| match part {
                    ValuePart::Template(template) => JsonValue::String(template.as_str().to_owned()),
                    // The JSON text is built from the parts the declaration owns.
                    ValuePart::Literal(literal) => literal.clone(),
                })
                .collect();
            Some(TemplateSource::new(JsonValue::Array(parts).to_string()))
        }
        ValueDeclaration::Object(_) | ValueDeclaration::Array(_) | ValueDeclaration::Members(_) => None,
    }
}

impl ObservationPlan {
    /// The plan of an entity template declaring `attributes`, compiling each distinct `observedAt`
    /// template once against `runner`, under `namespaces`. `origin` names the mapping document in a
    /// compile error.
    ///
    /// An attribute's own `observedAt` ranks it, and each instance's ranks that instance; every
    /// `observedAt` its sub-attributes declare, to any depth, is a template of the plan.
    ///
    /// # Errors
    /// Returns [`MappingError::UncompilableTemplate`] when an `observedAt` template cannot be
    /// compiled.
    pub fn of_declarations(
        attributes: &IndexMap<NameBuf, AttributeInstances<Written>>,
        namespaces: TemplateNamespaces,
        origin: &Path,
        runner: &mut TemplateRunner,
    ) -> Result<ObservationPlan> {
        let mut table = TemplateTable::default();
        let per_attribute = attributes.iter().map(|(name, instances)| table.note_declarations(name, instances)).collect();
        ObservationPlan::compiled(table, per_attribute, namespaces, origin, runner)
    }

    /// The plan compiling the templates `table` noted under `namespaces` and numbering the slots of
    /// `per_attribute`.
    fn compiled(
        table: TemplateTable,
        per_attribute: Vec<AttributeTemplates>,
        namespaces: TemplateNamespaces,
        origin: &Path,
        runner: &mut TemplateRunner,
    ) -> Result<ObservationPlan> {
        let location = TemplateLocation::new(Arc::from(origin), TemplateSite::ObservedAt);
        let templates = table
            .entries
            .into_iter()
            .map(|(source, attributes)| {
                let compiled = runner
                    .compile(&source, &location, namespaces)
                    .map_err(|error| MappingError::UncompilableTemplate {
                        location: location.clone(),
                        source: error,
                    })?;
                Ok(ObservedTemplate::new(source, compiled, attributes))
            })
            .collect::<Result<Vec<ObservedTemplate>>>()?;

        if templates.len() < 2 {
            return Ok(ObservationPlan {
                templates,
                slots: Vec::new(),
                by_attribute: Vec::new(),
            });
        }
        let mut slots = Vec::new();
        let mut slot_of = |template: Option<ObservedTemplateIndex>| {
            let template = template?;
            let index = slots.iter().position(|known| *known == template).unwrap_or_else(|| {
                slots.push(template);
                slots.len() - 1
            });
            Some(SlotIndex::new(index))
        };
        let by_attribute = per_attribute
            .into_iter()
            .map(|templates| AttributeSlots::new(slot_of(templates.declaration), templates.instances.into_iter().map(&mut slot_of).collect()))
            .collect();
        Ok(ObservationPlan {
            templates,
            slots,
            by_attribute,
        })
    }

    /// Whether the mapping declares an `observedAt` anywhere, so its records are ranked rather than
    /// merged.
    #[must_use]
    pub const fn is_temporal(&self) -> bool {
        !self.templates.is_empty()
    }

    /// Every distinct template, in the order the mapping first declares it.
    #[must_use]
    pub fn templates(&self) -> &[ObservedTemplate] {
        &self.templates
    }

    /// The template at `index`.
    #[must_use]
    pub fn template(&self, index: ObservedTemplateIndex) -> Option<&ObservedTemplate> {
        self.templates.get(index.get())
    }

    /// The template each slot ranks by, slot by slot; empty when the mapping declares at most one
    /// distinct template.
    #[must_use]
    pub fn slot_templates(&self) -> &[ObservedTemplateIndex] {
        &self.slots
    }

    /// The slots ranking the top-level attribute at `attribute` among the mapping's attributes, or
    /// `None` when the mapping has no slots.
    #[must_use]
    pub fn slots_of(&self, attribute: usize) -> Option<&AttributeSlots> {
        self.by_attribute.get(attribute)
    }

    /// Renders every distinct template once for one record, read with its run variables.
    ///
    /// An observation time is read as a time, which holds no null, so the nulls a reading filter
    /// leaves out of it are not counted.
    #[must_use]
    pub fn observe(&self, resolver: &TemplateResolver, input: TemplateInput<'_>) -> RenderedObservations {
        self.templates
            .iter()
            .map(|template| resolver.resolve(template.compiled(), input, &mut OmittedNulls::default()))
            .collect()
    }
}
