use crate::{
    attribute_reading::{Decision, ReadingLevel, RuleContext, decide},
    error::ScaffoldError,
    member_naming::{MemberNaming, NameChange, name_members},
    object_type_metadata::ObjectTypeMetadata,
    observed_values::ObservedValues,
    record_reference::RecordReference,
    reservation::NamingLevel,
    scaffold_note::{NotedMember, ScaffoldNote},
};
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, name::NameBuf};
use cassiopeia_ngsi_v2::entity::entity_type::EntityType;

/// What the rules decided for one attribute, or one metadata, before it is named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberPlan {
    /// What the notes call it, with its name as served.
    pub member: NotedMember,
    /// Where the templates read it, or `None` when no template can name it.
    pub reference: Option<RecordReference>,
    /// What it is written as.
    pub decision: Decision,
    /// The notes on it, in the order the rules met them.
    pub notes: Vec<ScaffoldNote>,
}

/// One member's plan with the name it is written under, or `None` when it is left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedPlan {
    /// The plan, its notes led by those on its name.
    pub plan: MemberPlan,
    /// The name, unless the member is left out.
    pub name: Option<NameBuf>,
}

/// The plan of `member`, served with `values` and, for an attribute, the `objectType` metadata
/// `object_type`, read through `reference` at `level`.
#[must_use]
pub fn plan_member(
    context: RuleContext<'_>,
    member: NotedMember,
    values: &ObservedValues,
    object_type: &ObjectTypeMetadata,
    reference: Option<RecordReference>,
    level: ReadingLevel,
) -> MemberPlan {
    let mut notes = Vec::new();
    let decision = if reference.is_some() {
        decide(context, &member, values, object_type, level, &mut notes)
    } else {
        notes.push(ScaffoldNote::UnreadableName {
            // The note owns the member it names, as every note does: notes outlive the plan.
            member: member.clone(),
        });
        Decision::LeftOut
    };
    MemberPlan {
        member,
        reference,
        decision,
        notes,
    }
}

/// `plans` of members of the type `entity_type` with the names they are written under at `level`,
/// in their order, each led by the notes on its name.
///
/// # Errors
/// Returns [`ScaffoldError::Name`] for a name the rules make no NGSI-LD name, which they never do.
pub fn name_plans(entity_type: &EntityType, plans: Vec<MemberPlan>, level: NamingLevel) -> Result<Vec<NamedPlan>, ScaffoldError> {
    let declared: Vec<(&NotedMember, NgsiLdAttributeKind)> = plans.iter().filter_map(|plan| plan.decision.kind().map(|kind| (&plan.member, kind))).collect();
    let mut named = name_members(entity_type, level, &declared)?
        .into_iter()
        .zip(&declared)
        .map(|(naming, (member, _))| {
            let notes = name_notes(member, &naming);
            (naming.name, notes)
        })
        .collect::<Vec<(NameBuf, Vec<ScaffoldNote>)>>()
        .into_iter();
    Ok(plans
        .into_iter()
        .map(|mut plan| {
            let name = plan.decision.kind().and_then(|_| named.next()).map(|(name, mut notes)| {
                notes.append(&mut plan.notes);
                plan.notes = notes;
                name
            });
            NamedPlan { plan, name }
        })
        .collect())
}

/// The notes on the name `naming` gives `member`: one naming the member it collided with, else one
/// for a repair and one for a reserved name.
fn name_notes(member: &NotedMember, naming: &MemberNaming<'_>) -> Vec<ScaffoldNote> {
    // Each note owns the members and the name it names, as every note does: notes outlive the plan.
    let repaired = || ScaffoldNote::NameRepaired {
        member: member.clone(),
        written: naming.name.clone(),
    };
    let reserved = |reservation| ScaffoldNote::NameReserved {
        member: member.clone(),
        reservation,
        written: naming.name.clone(),
    };
    match naming.change {
        NameChange::Kept => Vec::new(),
        NameChange::Repaired => vec![repaired()],
        NameChange::Reserved(reservation) => vec![reserved(reservation)],
        NameChange::RepairedAndReserved(reservation) => vec![repaired(), reserved(reservation)],
        NameChange::Collided(first) => vec![ScaffoldNote::NameCollided {
            member: member.clone(),
            first: first.clone(),
            written: naming.name.clone(),
        }],
    }
}

#[cfg(test)]
mod tests {
    use crate::test_cases::unreadable_name;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_name_no_template_can_read_is_left_out_with_a_note() {
        let scaffolded = unreadable_name().scaffolded();

        assert_eq!(scaffolded.attributes(), ["n"]);
        assert_eq!(scaffolded.notes(), ["`Device`: no template can read the name of `a'b\"c`; it is left out"]);
    }
}
