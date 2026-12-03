use crate::{
    dataset_keyed_declaration::{DatasetKeyedDeclaration, DatasetKeyedIndex, KeyedTime},
    document::{
        attribute_declaration::AttributeDeclaration,
        attribute_instances::AttributeInstances,
        qualifiers::QualifierDeclaration,
        structured_value::StructuredValue,
        template_form::Written,
        value_declaration::ValueDeclaration,
        value_part::ValuePart,
    },
    error::{MappingError, Result},
    observation_slot::{AttributeSlots, SlotIndex},
    observed_template::{ItemTemplateIndex, ObservedTemplate, ObservedTemplateIndex},
    rendered_observations::RenderedTimes,
    template::{TemplateSource, resolver::TemplateResolver, runner::TemplateRunner, template_input::TemplateInput, template_namespaces::TemplateNamespaces},
    template_location::TemplateLocation,
};
use cassiopeia_ngsi_ld::{entity::name::NameBuf, value::omitted_nulls::OmittedNulls};
use indexmap::IndexMap;
use serde_json::Value as JsonValue;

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
///
/// Clause 4.5.5 identifies an instance by its `datasetId`, so a declaration ranked by the `datasetId`
/// each record renders (see [`AttributeDeclaration::is_ranked_by_dataset_id`]) takes no slot: every
/// instance its records name is ranked on its own, by the declaration's `observedAt`. Every template
/// of a declaration with `each` reads the item of that `each`, which no record holds alone, so its
/// own `observedAt` is rendered for each item, and an `observedAt` of its sub-attributes ranks nothing.
#[derive(Debug, Clone, Default)]
pub struct ObservationPlan {
    /// Every distinct template rendered once for each record, in the order the mapping first
    /// declares it.
    templates: Vec<ObservedTemplate>,
    /// The `observedAt` of every declaration with `each` that is ranked by the `datasetId` each item
    /// renders, rendered for each item, in the order the mapping first declares it.
    item_templates: Vec<ObservedTemplate>,
    /// The template each slot ranks by, slot by slot. Empty unless the mapping declares more than one
    /// distinct template.
    slots: Vec<ObservedTemplateIndex>,
    /// The slots ranking each top-level attribute, by its position among the mapping's attributes.
    /// Empty whenever `slots` is.
    by_attribute: Vec<AttributeSlots>,
    /// The declarations keyed by the `datasetId` each record renders, in declaration order.
    keyed: Vec<DatasetKeyedDeclaration>,
}

/// How one declaration of a top-level attribute is ranked, before slots are numbered.
#[derive(Debug, Clone, Copy)]
enum DeclarationRanking {
    /// The declaration carries no `observedAt` of its own, so it follows the record observed last.
    Unobserved,
    /// The declaration is ranked in the slot of this template.
    Observed(ObservedTemplateIndex),
    /// The instances the declaration gives are keyed by the `datasetId` each record, or each item,
    /// renders, and each ranked by this template.
    KeyedByDataset(KeyedTime),
}

impl DeclarationRanking {
    /// The template the declaration takes a slot for, if it takes one.
    const fn slot_template(self) -> Option<ObservedTemplateIndex> {
        match self {
            DeclarationRanking::Observed(template) => Some(template),
            DeclarationRanking::Unobserved | DeclarationRanking::KeyedByDataset(_) => None,
        }
    }

    /// The template the instances of a declaration keyed by `datasetId` rank by.
    const fn keyed_template(self) -> Option<KeyedTime> {
        match self {
            DeclarationRanking::KeyedByDataset(template) => Some(template),
            DeclarationRanking::Unobserved | DeclarationRanking::Observed(_) => None,
        }
    }
}

/// How a top-level attribute and its instances are ranked, before slots are numbered.
struct AttributeTemplates {
    /// The ranking of an attribute that declares no instances.
    declaration: DeclarationRanking,
    /// The ranking of each declared instance, in declaration order.
    instances: Vec<DeclarationRanking>,
}

impl AttributeTemplates {
    /// The ranking of each declaration, in the order of
    /// [`AttributeInstances::declarations`]: the one, or each instance.
    fn declarations(&self) -> impl Iterator<Item = DeclarationRanking> + '_ {
        let declared_once = self.instances.is_empty().then_some(self.declaration);
        declared_once.into_iter().chain(self.instances.iter().copied())
    }
}

/// The distinct templates met while walking a mapping, with the attribute each declaration reading
/// one qualifies: those rendered for each record, and those rendered for each item of an `each`.
#[derive(Default)]
struct TemplateTable {
    entries: Vec<(TemplateSource, Vec<NameBuf>)>,
    items: Vec<(TemplateSource, Vec<NameBuf>)>,
}

/// Notes in `entries` that an `observedAt` qualifying the top-level attribute `attribute` reads
/// `source`, and returns the template's position among them.
fn note_entry(entries: &mut Vec<(TemplateSource, Vec<NameBuf>)>, attribute: &NameBuf, source: TemplateSource) -> usize {
    let index = if let Some(index) = entries.iter().position(|(known, _)| *known == source) {
        index
    } else {
        entries.push((source, Vec::new()));
        entries.len() - 1
    };
    if let Some((_, attributes)) = entries.get_mut(index) {
        // The table owns the name past the walk that borrows the mapping's attributes.
        attributes.push(attribute.clone());
    }
    index
}

impl TemplateTable {
    /// Notes that an `observedAt` qualifying the top-level attribute `attribute` reads `source`, and
    /// returns the template's index.
    fn note_source(&mut self, attribute: &NameBuf, source: TemplateSource) -> ObservedTemplateIndex {
        ObservedTemplateIndex::new(note_entry(&mut self.entries, attribute, source))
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

    /// Notes every `observedAt` the top-level attribute `name` declares, and returns how its
    /// declaration, or each of its instances, is ranked.
    fn note_declarations(&mut self, name: &NameBuf, instances: &AttributeInstances<Written>) -> AttributeTemplates {
        match instances {
            AttributeInstances::Single(declaration) => AttributeTemplates {
                declaration: self.note_declaration(name, declaration),
                instances: Vec::new(),
            },
            AttributeInstances::Multiple(instances) => AttributeTemplates {
                declaration: DeclarationRanking::Unobserved,
                instances: instances.iter().map(|instance| self.note_declaration(name, instance)).collect(),
            },
        }
    }

    /// Notes every `observedAt` the declaration `declaration` of the top-level attribute `name`
    /// declares, and returns how it is ranked.
    ///
    /// Every template of a declaration with `each` reads the item of that `each`, so its own
    /// `observedAt` is noted among the templates rendered for each item, and those of its
    /// sub-attributes, which no record renders alone, are not noted at all.
    fn note_declaration(&mut self, name: &NameBuf, declaration: &AttributeDeclaration<Written>) -> DeclarationRanking {
        let observed_at = declaration.qualifiers().observed_at().as_ref();
        if declaration.each().is_some() {
            return match observed_at.and_then(|observed_at| observed_template(observed_at.value())) {
                Some(source) => DeclarationRanking::KeyedByDataset(KeyedTime::Item(ItemTemplateIndex::new(note_entry(&mut self.items, name, source)))),
                None => DeclarationRanking::Unobserved,
            };
        }
        let own = self.note_qualifier(name, observed_at);
        self.note_sub_attributes(name, declaration);
        match own {
            None => DeclarationRanking::Unobserved,
            Some(template) if declaration.is_ranked_by_dataset_id() => DeclarationRanking::KeyedByDataset(KeyedTime::Record(template)),
            Some(template) => DeclarationRanking::Observed(template),
        }
    }
}

/// The template an `observedAt` reads its instant with: its template, or the JSON text of any other
/// value it declares, so an epoch written as a number reads as one; a structured one reads none.
fn observed_template(value: &ValueDeclaration<Written>) -> Option<TemplateSource> {
    match value {
        ValueDeclaration::Structured(StructuredValue::Template(template)) => Some(template.clone()),
        ValueDeclaration::Structured(StructuredValue::Literal(literal)) => Some(TemplateSource::new(literal.to_string())),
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
        ValueDeclaration::Structured(StructuredValue::Object(_) | StructuredValue::Array(_)) | ValueDeclaration::Members(_) => None,
    }
}

impl ObservationPlan {
    /// The plan of an entity template declaring `attributes`, compiling each distinct `observedAt`
    /// template once against `runner`, under `namespaces`. `location` names the mapping document in a
    /// compile error.
    ///
    /// An attribute's own `observedAt` ranks it, and each instance's ranks that instance, unless the
    /// declaration is keyed by the `datasetId` each record renders; every `observedAt` its
    /// sub-attributes declare, to any depth, is a template of the plan.
    ///
    /// # Errors
    /// Returns [`MappingError::UncompilableTemplate`] when an `observedAt` template cannot be
    /// compiled.
    pub fn of_declarations(
        attributes: &IndexMap<NameBuf, AttributeInstances<Written>>,
        namespaces: TemplateNamespaces,
        location: &TemplateLocation,
        runner: &mut TemplateRunner,
    ) -> Result<ObservationPlan> {
        let mut table = TemplateTable::default();
        let per_attribute = attributes.iter().map(|(name, instances)| table.note_declarations(name, instances)).collect();
        ObservationPlan::compiled(table, per_attribute, namespaces, location, runner)
    }

    /// The plan compiling the templates `table` noted under `namespaces` and numbering the slots of
    /// `per_attribute`.
    fn compiled(
        table: TemplateTable,
        per_attribute: Vec<AttributeTemplates>,
        namespaces: TemplateNamespaces,
        location: &TemplateLocation,
        runner: &mut TemplateRunner,
    ) -> Result<ObservationPlan> {
        let mut compile = |entries: Vec<(TemplateSource, Vec<NameBuf>)>| {
            entries
                .into_iter()
                .map(|(source, attributes)| {
                    let compiled = runner
                        .compile(&source, location, namespaces)
                        .map_err(|error| MappingError::UncompilableTemplate {
                            location: Box::new(location.clone()),
                            source: error,
                        })?;
                    Ok(ObservedTemplate::new(source, compiled, attributes))
                })
                .collect::<Result<Vec<ObservedTemplate>>>()
        };
        let templates = compile(table.entries)?;
        let item_templates = compile(table.items)?;
        let keyed = per_attribute
            .iter()
            .enumerate()
            .flat_map(|(attribute, templates)| {
                templates
                    .declarations()
                    .enumerate()
                    .filter_map(move |(declaration, ranking)| ranking.keyed_template().map(|time| DatasetKeyedDeclaration::new(attribute, declaration, time)))
            })
            .collect();

        if templates.len() < 2 {
            return Ok(ObservationPlan {
                templates,
                item_templates,
                slots: Vec::new(),
                by_attribute: Vec::new(),
                keyed,
            });
        }
        let mut slots = Vec::new();
        let mut slot_of = |ranking: DeclarationRanking| {
            let template = ranking.slot_template()?;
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
            item_templates,
            slots,
            by_attribute,
            keyed,
        })
    }

    /// Whether the mapping declares an `observedAt` that ranks its records, so they are ranked
    /// rather than merged.
    #[must_use]
    pub const fn is_temporal(&self) -> bool {
        !self.templates.is_empty() || !self.item_templates.is_empty()
    }

    /// Every distinct template rendered once for each record, in the order the mapping first
    /// declares it.
    #[must_use]
    pub fn templates(&self) -> &[ObservedTemplate] {
        &self.templates
    }

    /// The `observedAt` at `index` among those rendered for each item of an `each`.
    #[must_use]
    pub fn item_template(&self, index: ItemTemplateIndex) -> Option<&ObservedTemplate> {
        self.item_templates.get(index.get())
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

    /// The declarations keyed by the `datasetId` each record renders, in declaration order.
    #[must_use]
    pub fn keyed(&self) -> &[DatasetKeyedDeclaration] {
        &self.keyed
    }

    /// The declaration at `declaration` among those of the top-level attribute at `attribute`, when
    /// it is keyed by the `datasetId` each record renders.
    #[must_use]
    pub fn keyed_index(&self, attribute: usize, declaration: usize) -> Option<DatasetKeyedIndex> {
        self.keyed
            .iter()
            .position(|keyed| keyed.attribute() == attribute && keyed.declaration() == declaration)
            .map(DatasetKeyedIndex::new)
    }

    /// Renders every distinct template once for one record, read with its run variables.
    ///
    /// An observation time is read as a time, which holds no null, so the nulls a reading filter
    /// leaves out of it are not counted.
    #[must_use]
    pub fn observe(&self, resolver: &TemplateResolver, input: TemplateInput<'_>) -> RenderedTimes {
        self.templates
            .iter()
            .map(|template| resolver.resolve(template.compiled(), input, &mut OmittedNulls::default()))
            .collect()
    }
}
