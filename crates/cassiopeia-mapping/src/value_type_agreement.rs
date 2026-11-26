use crate::{
    compiled::{compiled_entity_template::CompiledEntityTemplate, compiled_mapping::CompiledMapping},
    declaration_trail::{DeclarationTrail, Nesting},
    document::{
        attribute_declaration::{AttributeDeclaration, SubAttributes},
        attribute_instances::AttributeInstances,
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
        context::ContextSource,
        entity_types::EntityTypes,
        name::NameBuf,
        value_type::ValueType,
    },
    value::types::TemporalValueType,
};
use cassiopeia_value_type_expansion::{error::ExpansionError, expanded_value_types::ExpandedValueTypes, value_type_expander::ValueTypeExpander};
use indexmap::IndexMap;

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

/// Checks that every `valueType` the entity templates of `mapping` declare agrees with the
/// attribute it is declared on, once expanded against the `@context` each entity is written with.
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
/// Each entity is expanded against the `@context` `contexts` attaches to its type, or against the core
/// `@context` alone when it attaches none. A mapping that declares no `valueType` is not expanded.
///
/// # Errors
/// Returns [`MappingError::UnexpandableValueType`] when a `@context` cannot be loaded or a value type
/// expands to no IRI, and [`MappingError::LanguagePropertyValueType`],
/// [`MappingError::ValueTypeContradictsTransformation`], or
/// [`MappingError::TimeValueTypeWithoutTransformation`] naming the first declaration that disagrees.
pub fn check_value_types(mapping: &CompiledMapping, expander: &ValueTypeExpander, contexts: &ContextSource) -> Result<()> {
    // A mapping format v4 document's own entity is checked before the synthetic entities its
    // relationships declare, so the first disagreement named is the one v4 names.
    let synthetic = mapping.entities().iter().filter(|template| template.declarer().is_some());
    mapping
        .own_entities()
        .chain(synthetic)
        .try_for_each(|template| check_template(template, expander, contexts))
}

/// Checks the `valueType`s one entity template declares.
fn check_template(template: &CompiledEntityTemplate, expander: &ValueTypeExpander, contexts: &ContextSource) -> Result<()> {
    let mut declarations = Vec::new();
    collect_declared(None, template.attributes(), &mut declarations);
    // The identifier's namespaces say which format the template was written in, and so how a value
    // is made to be read as a time: by a transformation in mapping format v4, by the spelling of the
    // `valueType` in mapping format v5.
    check_declarations(&declarations, template.entity_type(), template.id().namespaces(), expander, contexts)
}

/// Checks `declarations`, made by an entity of `entity_type`, against the `@context` its entities
/// are written with. Nothing is expanded when there are none.
fn check_declarations(
    declarations: &[Declaration<'_>],
    entity_type: &EntityTypes,
    namespaces: TemplateNamespaces,
    expander: &ValueTypeExpander,
    contexts: &ContextSource,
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
    let context = contexts.resolve(entity_type);
    let datatypes = expander.expand(context, compared).map_err(|source| unexpandable(declarations, first, source))?;

    declarations
        .iter()
        .try_for_each(|declaration| check(declaration, &datatypes, &lang_string, namespaces))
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

/// The refusal for a set of declarations that could not be expanded, naming the declaration whose
/// value type expands to no IRI, or the first one when the `@context` itself failed.
fn unexpandable(declarations: &[Declaration<'_>], first: &Declaration<'_>, source: ExpansionError) -> MappingError {
    let culprit = match &source {
        ExpansionError::NotAnIri { value_type } => declarations.iter().find(|declaration| declaration.value_type == value_type).unwrap_or(first),
        ExpansionError::CoreContext(_) | ExpansionError::Client(_) | ExpansionError::Context(_) | ExpansionError::Expansion(_) => first,
    };

    MappingError::UnexpandableValueType {
        // The error owns what it names, since it outlives the mapping it is met on.
        attribute: culprit.path.clone(),
        value_type: Box::new(culprit.value_type.clone()),
        source: Box::new(source),
    }
}

/// Checks one declaration, of a template reading `namespaces`, against its attribute's type and
/// conversion.
fn check(declaration: &Declaration<'_>, expanded: &ExpandedValueTypes, lang_string: &ValueType, namespaces: TemplateNamespaces) -> Result<()> {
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
                // The error owns what it names, since it outlives the mapping it is met on.
                attribute: path.clone(),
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
            // The error owns what it names, since it outlives the mapping it is met on.
            attribute: path.clone(),
            value_type: Box::new(value_type.clone()),
            transformation: Transformation::reading(implied),
            implied,
        }),
        (None, Some(named)) => match namespaces {
            TemplateNamespaces::V4 => Err(MappingError::TimeValueTypeWithoutTransformation {
                // The error owns what it names, since it outlives the mapping it is met on.
                attribute: path.clone(),
                value_type: Box::new(value_type.clone()),
                named,
                needed: Transformation::reading(named),
            }),
            TemplateNamespaces::Entities => match kind {
                NgsiLdAttributeKind::Property | NgsiLdAttributeKind::ListProperty => Err(MappingError::TimeValueTypeSpelling {
                    // The error owns what it names, since it outlives the mapping it is met on.
                    attribute: path.clone(),
                    value_type: Box::new(value_type.clone()),
                    named,
                }),
                NgsiLdAttributeKind::GeoProperty
                | NgsiLdAttributeKind::LanguageProperty
                | NgsiLdAttributeKind::VocabProperty
                | NgsiLdAttributeKind::JsonProperty
                | NgsiLdAttributeKind::Relationship
                | NgsiLdAttributeKind::ListRelationship => Err(MappingError::TimeValueTypeNotHeld {
                    // The error owns what it names, since it outlives the mapping it is met on.
                    attribute: path.clone(),
                    value_type: Box::new(value_type.clone()),
                    named,
                    kind: *kind,
                }),
            },
        },
        (None, None) => Ok(()),
    }
}
