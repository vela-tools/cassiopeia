use crate::{
    attribute_reading::{Decision, ReadingLevel, RuleContext, decide},
    error::ScaffoldError,
    member_naming::{MemberNaming, name_members},
    object_type_metadata::ObjectTypeMetadata,
    observed_values::ObservedValues,
    record_reference::RecordReference,
    reservation::NamingLevel,
    scaffold_note::{NotedMember, ScaffoldNote},
};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use cassiopeia_ngsi_v2::entity::entity_type::EntityType;

/// What the rules decided for one attribute, or one metadata, before it is named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberPlan<'o> {
    /// The name, as served.
    pub served: &'o str,
    /// What the notes call it.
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
pub struct NamedPlan<'o> {
    /// The plan, its notes led by those on its name.
    pub plan: MemberPlan<'o>,
    /// The name, unless the member is left out.
    pub name: Option<NameBuf>,
}

/// The plan of `member`, served as `served` with `values` and, for an attribute, the `objectType`
/// metadata `object_type`, read through `reference` at `level`.
#[must_use]
pub fn plan_member<'o>(
    context: RuleContext<'_>,
    member: NotedMember,
    served: &'o str,
    values: &ObservedValues,
    object_type: &ObjectTypeMetadata,
    reference: Option<RecordReference>,
    level: ReadingLevel,
) -> MemberPlan<'o> {
    let mut notes = Vec::new();
    let decision = if reference.is_some() {
        decide(context, &member, served, values, object_type, level, &mut notes)
    } else {
        notes.push(ScaffoldNote::UnreadableName {
            entity_type: context.entity_type.clone(),
            // The note names the member apart from the plan that keeps it.
            member: member.clone(),
        });
        Decision::LeftOut
    };
    MemberPlan {
        served,
        member,
        reference,
        decision,
        notes,
    }
}

/// `plans` with the names they are written under at `level`, in their order, each led by the notes
/// on its name. `first` names a member by its served name, for the note on two names that repair to
/// one name.
///
/// # Errors
/// Returns [`ScaffoldError::Name`] for a name the rules make no NGSI-LD name, which they never do.
pub fn name_plans<'o>(
    entity_type: &EntityType,
    plans: Vec<MemberPlan<'o>>,
    level: NamingLevel,
    first: impl Fn(&str) -> NotedMember,
) -> Result<Vec<NamedPlan<'o>>, ScaffoldError> {
    let declared: Vec<(&str, _)> = plans.iter().filter_map(|plan| plan.decision.kind().map(|kind| (plan.served, kind))).collect();
    let mut names = name_members(level, &declared)?.into_iter();
    Ok(plans
        .into_iter()
        .map(|mut plan| {
            let naming = plan.decision.kind().and_then(|_| names.next());
            let name = naming.map(|naming| {
                let mut notes = name_notes(entity_type, &plan.member, &naming, &first);
                notes.append(&mut plan.notes);
                plan.notes = notes;
                naming.name
            });
            NamedPlan { plan, name }
        })
        .collect())
}

/// The notes on the name `naming` gives `member`: one naming the name it collided with, else one
/// for a repair and one for a reserved name.
fn name_notes(entity_type: &EntityType, member: &NotedMember, naming: &MemberNaming<'_>, first: impl Fn(&str) -> NotedMember) -> Vec<ScaffoldNote> {
    // Each note names the type, the member and the name apart from the plan that keeps them.
    if let Some(collided_with) = naming.collided_with {
        return vec![ScaffoldNote::NameCollided {
            entity_type: entity_type.clone(),
            member: member.clone(),
            first: first(collided_with),
            written: naming.name.clone(),
        }];
    }
    let repaired = naming.repaired.then(|| ScaffoldNote::NameRepaired {
        entity_type: entity_type.clone(),
        member: member.clone(),
        written: naming.name.clone(),
    });
    let reserved = naming.reservation.map(|reservation| ScaffoldNote::NameReserved {
        entity_type: entity_type.clone(),
        member: member.clone(),
        reservation,
        written: naming.name.clone(),
    });
    repaired.into_iter().chain(reserved).collect()
}
