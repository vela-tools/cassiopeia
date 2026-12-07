use crate::{
    attribute_kind::TypeRow,
    attribute_reading::{ReadingLevel, RuleContext},
    declaration_building::declaration,
    error::ScaffoldError,
    member_plan::{name_plans, plan_member},
    observed_type::ObservedType,
    record_reference::RecordReference,
    reservation::NamingLevel,
    scaffold_note::{NotedMember, ScaffoldNote},
    sub_attributes::attribute_members,
};
use cassiopeia_mapping::document::{attribute_instances::AttributeInstances, template_form::Written};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use cassiopeia_ngsi_v2::attribute_name::AttributeName;
use indexmap::IndexMap;

/// The attribute declarations of the entity template of the type `observed` describes, keyed by the
/// names they are written under, in the order the attributes were first seen, every note on the way
/// added to `notes`, attribute by attribute.
///
/// # Errors
/// Returns [`ScaffoldError::Name`] for a name the rules make no NGSI-LD name, and
/// [`ScaffoldError::UriTemplate`] for a template that can never render a URI, neither of which the
/// rules give.
pub fn attribute_declarations(
    context: RuleContext<'_>,
    observed: &ObservedType,
    notes: &mut Vec<ScaffoldNote>,
) -> Result<IndexMap<NameBuf, AttributeInstances<Written>>, ScaffoldError> {
    let plans = observed
        .attributes()
        .iter()
        .map(|(served, attribute)| {
            plan_member(
                context,
                // The note names the attribute apart from what was observed of it.
                NotedMember::Attribute(served.clone()),
                served.as_str(),
                attribute.values(),
                attribute.object_type(),
                RecordReference::attribute(served.as_str()),
                ReadingLevel::Attribute,
            )
        })
        .collect();
    let named = name_plans(context.entity_type, plans, NamingLevel::Entity, |first| {
        NotedMember::Attribute(AttributeName::from(first.to_owned()))
    })?;
    let mut declarations = IndexMap::with_capacity(named.len());
    for (named, (served, attribute)) in named.into_iter().zip(observed.attributes()) {
        notes.extend(named.plan.notes);
        let (Some(name), Some(reference)) = (named.name, named.plan.reference) else {
            continue;
        };
        let row = TypeRow::of_all(attribute.values().types());
        let members = attribute_members(context, served, attribute, &reference, (&named.plan.decision, row), notes)?;
        if let Some(declaration) = declaration(context.entity_type, named.plan.decision, &reference, members)? {
            declarations.insert(name, AttributeInstances::Single(Box::new(declaration)));
        }
    }
    Ok(declarations)
}
