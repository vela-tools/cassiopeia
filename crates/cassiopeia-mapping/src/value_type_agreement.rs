use crate::{
    attribute_location::AttributeLocation,
    compiled::{compiled_entity_template::CompiledEntityTemplate, compiled_mapping::CompiledMapping},
    declaration_root::DeclarationRoot,
    declaration_trail::{DeclarationTrail, Nesting},
    document::{
        attribute_declaration::{AttributeDeclaration, SubAttributes},
        attribute_instances::AttributeInstances,
        entity_label::EntityLabel,
        template_form::Compiled,
    },
    error::{MappingError, Result},
    template::template_namespaces::TemplateNamespaces,
    transformation::Transformation,
};
use cassiopeia_ngsi_ld::{
    entity::{
        attribute::NgsiLdAttributeKind,
        attribute_path::AttributePath,
        context::{ContextSource, NgsiLdContext},
        name::NameBuf,
        value_type::ValueType,
    },
    value::types::TemporalValueType,
};
use cassiopeia_value_type_expansion::{error::ExpansionError, expanded_value_types::ExpandedValueTypes, value_type_expander::ValueTypeExpander};
use indexmap::IndexMap;
use std::{path::Path, sync::Arc};

/// The time value data types of ETSI GS CIM 009 v1.9.1 clause 4.6.3, which a declared `valueType` may
/// name.
const TIME_DATA_TYPES: [TemporalValueType; 3] = [TemporalValueType::DateTime, TemporalValueType::Date, TemporalValueType::Time];

/// One declared `valueType` and what the attribute that declares it, for itself or for one of its
/// instances, reads.
struct Declaration<'a> {
    /// Where the attribute, or sub-attribute, the value type is declared for sits, from its
    /// top-level attribute down.
    path: AttributePath,
    /// The attribute's type, which a `LanguageProperty`'s value type has to agree with.
    kind: NgsiLdAttributeKind,
    /// The time value data type the attribute reads its value, or each item, as, if any.
    temporal_reading: Option<TemporalValueType>,
    /// The value type as declared.
    value_type: &'a ValueType,
}

/// The document and the entity template whose declarations are checked, which a refusal names each
/// of them beneath.
struct CheckedTemplate<'a> {
    /// The mapping document.
    document: &'a Arc<Path>,
    /// The entity template, for a mapping format v5 document.
    entity: Option<&'a EntityLabel>,
}

impl CheckedTemplate<'_> {
    /// Where the attribute at `attribute` is declared.
    fn locate(&self, attribute: &AttributePath) -> AttributeLocation {
        AttributeLocation {
            // The refusal owns the label it names the attribute beneath, since it outlives the
            // mapping it is met on.
            root: DeclarationRoot::new(Arc::clone(self.document), self.entity.cloned().map(Arc::new)),
            // The refusal owns the path, which the checked declaration keeps for the next refusal.
            attribute: attribute.clone(),
        }
    }
}

/// Checks that every `valueType` the entity templates of `mapping`, read from the document at
/// `document`, declare agrees with the attribute it is declared on, once expanded against the
/// `@context` each entity is written with.
///
/// Two spellings name the same datatype only when they expand to the same IRI, so `DateTime`,
/// `ngsi-ld:DateTime` and `https://uri.etsi.org/ngsi-ld/DateTime` all name a `DateTime` under the core
/// `@context`. A `valueType` types a Property's `value` and each item of a `ListProperty`'s
/// `valueList` (clause 4.5.2, table 5.2.36-1), so a declaration agrees when:
///
/// - on a `LanguageProperty`, it names `langString`, the only value type table 5.2.32-1 admits;
/// - beside a `datetime`, `date` or `time` transformation, it names the data type every value that
///   transformation reads has (Annex C.6);
/// - naming a `DateTime`, `Date` or `Time`, the attribute reads its values through the matching
///   transformation, the only way they are sure to have the form clause 4.6.3 requires.
///
/// Each entity is expanded against the `@context` `contexts` attaches to its type and data models, or
/// against the core `@context` alone when it attaches none. A mapping that declares no `valueType` is not expanded.
///
/// The check runs when the run starts, after the document has loaded, so a refusal names the
/// attribute by its path, beneath the label of its entity template in a mapping format v5 document,
/// and the document, as a refusal while the document loads does.
///
/// # Errors
/// Returns [`MappingError::UnexpandableValueType`] when a `@context` cannot be loaded or a value type
/// expands to no IRI, and [`MappingError::LanguagePropertyValueType`],
/// [`MappingError::ValueTypeContradictsTransformation`], or
/// [`MappingError::TimeValueTypeWithoutTransformation`] naming the first declaration that disagrees.
pub fn check_value_types(mapping: &CompiledMapping, document: &Path, expander: &ValueTypeExpander, contexts: &ContextSource) -> Result<()> {
    let document: Arc<Path> = Arc::from(document);
    // A mapping format v4 document's own entity is checked before the synthetic entities its
    // relationships declare, so the first disagreement named is the one v4 names.
    let synthetic = mapping.entities().iter().filter(|template| template.declarer().is_some());
    mapping
        .own_entities()
        .chain(synthetic)
        .try_for_each(|template| check_template(template, &document, expander, contexts))
}

/// Checks the `valueType`s one entity template, of the document at `document`, declares.
fn check_template(template: &CompiledEntityTemplate, document: &Arc<Path>, expander: &ValueTypeExpander, contexts: &ContextSource) -> Result<()> {
    let mut declarations = Vec::new();
    collect_declared(None, template.attributes(), &mut declarations);
    // The identifier's namespaces say which format the template was written in, and so how a value
    // is made to be read as a time: by a transformation in mapping format v4, by the spelling of the
    // `valueType` in mapping format v5.
    let context = contexts.resolve(template.typing());
    let namespaces = template.id().namespaces();
    let checked = CheckedTemplate {
        document,
        entity: namespaces.reads_entities().then(|| template.label()),
    };
    check_declarations(&declarations, &checked, namespaces, expander, context)
}

/// Checks `declarations`, declared in `checked`, against `context`, the `@context` their entities are
/// written with. Nothing is expanded when there are none.
fn check_declarations(
    declarations: &[Declaration<'_>],
    checked: &CheckedTemplate<'_>,
    namespaces: TemplateNamespaces,
    expander: &ValueTypeExpander,
    context: Option<&NgsiLdContext>,
) -> Result<()> {
    let Some(first) = declarations.first() else {
        return Ok(());
    };
    let references = TIME_DATA_TYPES.map(ValueType::from);
    let lang_string = ValueType::lang_string();
    let compared = declarations
        .iter()
        .map(|declaration| declaration.value_type)
        .chain(references.iter())
        .chain([&lang_string]);
    let datatypes = expander
        .expand(context, compared)
        .map_err(|source| unexpandable(checked, declarations, first, source))?;

    declarations
        .iter()
        .try_for_each(|declaration| check(declaration, checked, &datatypes, &lang_string, namespaces))
}

/// Gathers every `valueType` declared on one level of compiled attributes, which sit below the
/// declarations `owners` holds, and on their sub-attributes: first every declaration's own, each
/// instance's included, then each declaration's sub-attributes.
fn collect_declared<'a>(
    owners: Option<&DeclarationTrail<'_>>,
    attributes: &'a IndexMap<NameBuf, AttributeInstances<Compiled>>,
    declarations: &mut Vec<Declaration<'a>>,
) {
    for (name, instances) in attributes {
        collect_level(owners, name, instances.declarations(), declarations);
    }
}

/// Gathers every `valueType` the declarations `declared` of the attribute `name` declare, then those
/// of their sub-attributes.
fn collect_level<'a>(
    owners: Option<&DeclarationTrail<'_>>,
    name: &NameBuf,
    declared: &'a [AttributeDeclaration<Compiled>],
    declarations: &mut Vec<Declaration<'a>>,
) {
    declarations.extend(declared.iter().filter_map(|declaration| {
        Some(Declaration {
            path: DeclarationTrail::path_of(owners, name),
            kind: declaration.kind(),
            temporal_reading: declaration.temporal_reading(),
            value_type: declaration.value_type()?,
        })
    }));
    let qualified = DeclarationTrail::below(name, Nesting::SubAttribute, owners);
    for declaration in declared {
        collect_sub_attributes(Some(&qualified), declaration.sub_attributes(), declarations);
    }
}

/// Gathers every `valueType` the sub-attributes `sub_attributes` declare, to any depth.
fn collect_sub_attributes<'a>(owners: Option<&DeclarationTrail<'_>>, sub_attributes: &'a SubAttributes<Compiled>, declarations: &mut Vec<Declaration<'a>>) {
    for (name, instances) in sub_attributes {
        collect_level(owners, name, instances.declarations(), declarations);
    }
}

/// The refusal for a set of declarations, declared in `checked`, that could not be expanded, naming
/// the declaration whose value type expands to no IRI, or the first one when the `@context` itself
/// failed.
fn unexpandable(checked: &CheckedTemplate<'_>, declarations: &[Declaration<'_>], first: &Declaration<'_>, source: ExpansionError) -> MappingError {
    let culprit = match &source {
        ExpansionError::NotAnIri { value_type } => declarations.iter().find(|declaration| declaration.value_type == value_type).unwrap_or(first),
        ExpansionError::CoreContext(_) | ExpansionError::Client(_) | ExpansionError::Context(_) | ExpansionError::Expansion(_) => first,
    };

    MappingError::UnexpandableValueType {
        attribute: Box::new(checked.locate(&culprit.path)),
        value_type: Box::new(culprit.value_type.clone()),
        source: Box::new(source),
    }
}

/// Checks one declaration, of a template reading `namespaces` and declared in `checked`, against its
/// attribute's type and conversion.
fn check(
    declaration: &Declaration<'_>,
    checked: &CheckedTemplate<'_>,
    expanded: &ExpandedValueTypes,
    lang_string: &ValueType,
    namespaces: TemplateNamespaces,
) -> Result<()> {
    let Declaration {
        path,
        kind,
        temporal_reading,
        value_type,
    } = declaration;
    let value_type = *value_type;

    if let NgsiLdAttributeKind::LanguageProperty = kind {
        return if expanded.same_datatype(value_type, lang_string) {
            Ok(())
        } else {
            Err(MappingError::LanguagePropertyValueType {
                attribute: Box::new(checked.locate(path)),
                value_type: Box::new(value_type.clone()),
            })
        };
    }

    let named = TIME_DATA_TYPES
        .into_iter()
        .find(|time| expanded.same_datatype(value_type, &ValueType::from(*time)));

    match (*temporal_reading, named) {
        (Some(implied), Some(named)) if implied == named => Ok(()),
        (Some(implied), Some(_) | None) => Err(MappingError::ValueTypeContradictsTransformation {
            attribute: Box::new(checked.locate(path)),
            value_type: Box::new(value_type.clone()),
            transformation: Transformation::reading(implied),
            implied,
        }),
        (None, Some(named)) => match namespaces {
            TemplateNamespaces::V4 => Err(MappingError::TimeValueTypeWithoutTransformation {
                attribute: Box::new(checked.locate(path)),
                value_type: Box::new(value_type.clone()),
                named,
                needed: Transformation::reading(named),
            }),
            TemplateNamespaces::Entities => match kind {
                NgsiLdAttributeKind::Property | NgsiLdAttributeKind::ListProperty => Err(MappingError::TimeValueTypeSpelling {
                    attribute: Box::new(checked.locate(path)),
                    value_type: Box::new(value_type.clone()),
                    named,
                }),
                NgsiLdAttributeKind::GeoProperty
                | NgsiLdAttributeKind::LanguageProperty
                | NgsiLdAttributeKind::VocabProperty
                | NgsiLdAttributeKind::JsonProperty
                | NgsiLdAttributeKind::Relationship
                | NgsiLdAttributeKind::ListRelationship => Err(MappingError::TimeValueTypeNotHeld {
                    attribute: Box::new(checked.locate(path)),
                    value_type: Box::new(value_type.clone()),
                    named,
                    kind: *kind,
                }),
            },
        },
        (None, None) => Ok(()),
    }
}
