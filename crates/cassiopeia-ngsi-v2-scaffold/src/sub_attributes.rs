use crate::{
    attribute_reading::{Decision, ReadingLevel, RuleContext, decoding},
    declaration_building::{DeclarationMembers, declaration},
    error::ScaffoldError,
    member_plan::{name_plans, plan_member},
    metadata_reading::{MetadataReading, observed_at},
    object_type_metadata::ObjectTypeMetadata,
    observed_attribute::ObservedAttribute,
    observed_time::{BothTimes, ObservedAtSource},
    record_reference::{ReadMember, RecordReference},
    reservation::NamingLevel,
    scaffold_note::{NotedMember, ScaffoldNote},
};
use cassiopeia_mapping::document::{attribute_declaration::SubAttributes, attribute_instances::AttributeInstances};
use cassiopeia_ngsi_v2::{attribute_name::AttributeName, metadata_name::MetadataName};

/// What the attribute `attribute`, read through `reference`, observed as `observed` and written as
/// `parent`, holds besides its value: its `observedAt`, its `unitCode` and its metadata as
/// sub-attributes, every note on the way added to `notes`.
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
    parent: &Decision,
    notes: &mut Vec<ScaffoldNote>,
) -> Result<DeclarationMembers, ScaffoldError> {
    // Each note owns the attribute it names, as every note does: notes outlive the observation they
    // are made from.
    let this_attribute = || NotedMember::Attribute(attribute.clone());
    let time = observed.time();
    if time.source() == ObservedAtSource::Either {
        notes.push(ScaffoldNote::MixedObservedTimes { member: this_attribute() });
    }
    if time.both() == BothTimes::Seen {
        notes.push(ScaffoldNote::BothObservedTimes { member: this_attribute() });
    }
    let mut unit_code = None;
    let mut plans = Vec::new();
    for (name, values) in observed.metadata() {
        match MetadataReading::of(name, parent) {
            MetadataReading::NotWritten | MetadataReading::ObservedAt | MetadataReading::ObjectType => {}
            MetadataReading::UnitCode => {
                unit_code = reference.metadata(name).map(|unit| unit.read(ReadMember::Value, decoding(context, values)));
            }
            MetadataReading::SubAttribute => plans.push(plan_member(
                context,
                metadata_member(attribute, name),
                values,
                &ObjectTypeMetadata::Absent,
                reference.metadata(name),
                ReadingLevel::Metadata,
            )),
        }
    }
    let mut sub_attributes = SubAttributes::new();
    if let Some(kind) = parent.kind() {
        for named in name_plans(context.entity_type, plans, NamingLevel::Declaration(kind))? {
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

/// What the notes call the metadata `metadata` of `attribute`.
fn metadata_member(attribute: &AttributeName, metadata: &MetadataName) -> NotedMember {
    // The note names the attribute and the metadata apart from what was observed of them.
    NotedMember::Metadata {
        attribute: attribute.clone(),
        metadata: metadata.clone(),
    }
}
