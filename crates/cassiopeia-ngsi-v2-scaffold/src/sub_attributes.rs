use crate::{
    attribute_kind::TypeRow,
    attribute_reading::{Decision, ReadingLevel, RuleContext, decoding},
    declaration_building::{DeclarationMembers, declaration},
    error::ScaffoldError,
    member_plan::{name_plans, plan_member},
    metadata_reading::{MetadataReading, UNIT_CODE, observed_at},
    object_type_metadata::ObjectTypeMetadata,
    observed_attribute::ObservedAttribute,
    observed_time::ObservedAtSource,
    record_reference::RecordReference,
    reservation::NamingLevel,
    scaffold_note::{NotedMember, ScaffoldNote},
};
use cassiopeia_mapping::{
    document::{attribute_declaration::SubAttributes, attribute_instances::AttributeInstances},
    template::TemplateSource,
};
use cassiopeia_ngsi_v2::{attribute_name::AttributeName, metadata_name::MetadataName, served_member::VALUE_MEMBER};

/// What the attribute `attribute`, read through `reference`, observed as `observed`, written as
/// `parent` and of types that fall in `row`, holds besides its value: its `observedAt`, its
/// `unitCode` and its metadata as sub-attributes, every note on the way added to `notes`.
///
/// # Errors
/// Returns [`ScaffoldError::Name`] for a name the rules make no NGSI-LD name, and
/// [`ScaffoldError::UriTemplate`] for a template that can never render a URI, neither of which the
/// rules give.
pub fn attribute_members(
    context: RuleContext<'_>,
    attribute: &AttributeName,
    observed: &ObservedAttribute,
    reference: &RecordReference,
    (parent, row): (&Decision, Option<TypeRow>),
    notes: &mut Vec<ScaffoldNote>,
) -> Result<DeclarationMembers, ScaffoldError> {
    let this_attribute = || NotedMember::Attribute(attribute.clone());
    let time = observed.time();
    if time.source() == ObservedAtSource::Either {
        notes.push(ScaffoldNote::MixedObservedTimes {
            entity_type: context.entity_type.clone(),
            member: this_attribute(),
        });
    }
    if time.both_seen() {
        notes.push(ScaffoldNote::BothObservedTimes {
            entity_type: context.entity_type.clone(),
            member: this_attribute(),
        });
    }
    let mut unit_code = None;
    let mut plans = Vec::new();
    for (name, values) in observed.metadata() {
        match MetadataReading::of(name, parent, row) {
            MetadataReading::NotWritten | MetadataReading::ObservedAt | MetadataReading::ObjectType => {}
            MetadataReading::UnitCode => {
                unit_code = reference
                    .metadata(UNIT_CODE)
                    .map(|unit| TemplateSource::new(unit.read(VALUE_MEMBER, decoding(context, values))));
            }
            MetadataReading::SubAttribute => plans.push(plan_member(
                context,
                metadata_member(attribute, name.as_str()),
                name.as_str(),
                values,
                &ObjectTypeMetadata::Absent,
                reference.metadata(name.as_str()),
                ReadingLevel::Metadata,
            )),
        }
    }
    let mut sub_attributes = SubAttributes::new();
    if let Some(kind) = parent.kind() {
        for named in name_plans(context.entity_type, plans, NamingLevel::Declaration(kind), |first| {
            metadata_member(attribute, first)
        })? {
            notes.extend(named.plan.notes);
            let (Some(name), Some(reference)) = (named.name, named.plan.reference) else {
                continue;
            };
            if let Some(declaration) = declaration(context.entity_type, named.plan.decision, &reference, DeclarationMembers::default())? {
                sub_attributes.insert(name, AttributeInstances::Single(Box::new(declaration)));
            }
        }
    }
    Ok(DeclarationMembers {
        observed_at: observed_at(reference, time.source()),
        unit_code,
        sub_attributes,
    })
}

/// What the notes call the metadata served as `metadata` of `attribute`.
fn metadata_member(attribute: &AttributeName, metadata: &str) -> NotedMember {
    NotedMember::Metadata {
        // The note names the attribute apart from what was observed of it.
        attribute: attribute.clone(),
        metadata: MetadataName::from(metadata.to_owned()),
    }
}
