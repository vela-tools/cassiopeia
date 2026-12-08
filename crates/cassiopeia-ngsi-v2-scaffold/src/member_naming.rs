use crate::{
    error::ScaffoldError,
    name_allocation::{Candidate, NameComparison, Standing, allocate},
    name_repair::{RepairedName, repaired_name},
    reservation::{NamingLevel, Reservation},
    scaffold_note::NotedMember,
};
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, error::NgsiLdError, name::NameBuf};
use cassiopeia_ngsi_v2::entity::entity_type::EntityType;

/// Why an attribute, or a metadata, is written under a name other than its served name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameChange<'m> {
    /// It is not: the served name is an NGSI-LD name the mapping reader keeps no other meaning for.
    Kept,
    /// The served name is no NGSI-LD name and was repaired.
    Repaired,
    /// The served name is one the mapping reader keeps, and is followed by `_`.
    Reserved(Reservation),
    /// The served name was repaired to a name the mapping reader keeps, and followed by `_`.
    RepairedAndReserved(Reservation),
    /// The name it was given was taken first by this member, and it was numbered.
    Collided(&'m NotedMember),
}

/// The name one attribute, or one metadata, is written under, and why it is not its served name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberNaming<'m> {
    /// The name.
    pub name: NameBuf,
    /// Why it is not the served name.
    pub change: NameChange<'m>,
}

/// The names the members `members` of the type `entity_type`, each with the type of its
/// declaration, are written under at `level`, in their order: each repaired, followed by `_` where
/// the mapping reader keeps the name, and numbered where two served names give one name.
///
/// # Errors
/// Returns [`ScaffoldError::Name`] for a name the rules make no NGSI-LD name, which they never do.
pub fn name_members<'m>(
    entity_type: &EntityType,
    level: NamingLevel,
    members: &[(&'m NotedMember, NgsiLdAttributeKind)],
) -> Result<Vec<MemberNaming<'m>>, ScaffoldError> {
    let mut asked = Vec::with_capacity(members.len());
    let mut candidates = Vec::with_capacity(members.len());
    for &(member, kind) in members {
        let repaired = repaired_name(member.served()).map_err(no_name(entity_type, member))?;
        let reservation = level.reservation(repaired.name(), kind);
        let (text, standing, change) = match (&repaired, reservation) {
            (RepairedName::Kept(name), None) => (name.to_string(), Standing::Kept, NameChange::Kept),
            (RepairedName::Repaired(name), None) => (name.to_string(), Standing::Numbered, NameChange::Repaired),
            (RepairedName::Kept(name), Some(reservation)) => (format!("{name}_"), Standing::Numbered, NameChange::Reserved(reservation)),
            (RepairedName::Repaired(name), Some(reservation)) => (format!("{name}_"), Standing::Numbered, NameChange::RepairedAndReserved(reservation)),
        };
        asked.push((member, change));
        candidates.push(Candidate { text, standing, owner: member });
    }
    allocate(candidates, NameComparison::Exact)
        .into_iter()
        .zip(asked)
        .map(|(allocated, (member, change))| {
            Ok(MemberNaming {
                name: NameBuf::new(allocated.text).map_err(no_name(entity_type, member))?,
                change: allocated.collided_with.map_or(change, NameChange::Collided),
            })
        })
        .collect()
}

/// What makes the error of the member `member` of `entity_type` the rules give no name.
fn no_name<'e>(entity_type: &'e EntityType, member: &'e NotedMember) -> impl FnOnce(NgsiLdError) -> ScaffoldError + 'e {
    move |source| ScaffoldError::Name {
        // The error names the type and the member apart from the observation they were read from.
        entity_type: entity_type.clone(),
        member: member.clone(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        member_naming::{NameChange, name_members},
        reservation::{NamingLevel, Reservation},
        scaffold_note::NotedMember,
        test_cases::{illegal_names, legal_names, names_of_one_repair},
    };
    use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
    use cassiopeia_ngsi_v2::{attribute_name::AttributeName, entity::entity_type::EntityType};
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn a_name_is_repaired_reserved_and_numbered_where_it_has_to_be() {
        let members = ["NO2", "temperature-max", "scope", "a-b", "a.b", "@scope"].map(|name| NotedMember::Attribute(AttributeName::from(name.to_owned())));
        let declared: Vec<(&NotedMember, NgsiLdAttributeKind)> = members.iter().map(|member| (member, NgsiLdAttributeKind::Property)).collect();

        let named = name_members(&EntityType::from("Device".to_owned()), NamingLevel::Entity, &declared).unwrap();

        assert_eq!(
            named.iter().map(|naming| naming.name.as_str()).collect::<Vec<_>>(),
            ["NO2", "temperature_max", "scope_", "a_b", "a_b_2", "x__scope"]
        );
        assert_eq!(
            named.iter().map(|naming| naming.change).collect::<Vec<_>>(),
            [
                NameChange::Kept,
                NameChange::Repaired,
                NameChange::Reserved(Reservation::EntityMember),
                NameChange::Repaired,
                NameChange::Collided(&members[3]),
                NameChange::Repaired,
            ]
        );
    }

    #[test]
    fn a_legal_name_is_kept() {
        let scaffolded = legal_names().scaffolded();

        assert_eq!(scaffolded.attributes(), ["NO2", "ns:temp", "größe"]);
        assert_eq!(scaffolded.member("NO2"), Some(&json!({"value": "{{ attributes.NO2.value }}"})));
        assert_eq!(
            scaffolded.member("ns:temp"),
            Some(&json!({"value": "{% if attributes['ns:temp'] %}{{ attributes['ns:temp'].value }}{% endif %}"}))
        );
        assert_eq!(scaffolded.notes(), Vec::<String>::new());
    }

    #[test]
    fn an_illegal_name_is_repaired_and_reported() {
        let scaffolded = illegal_names().scaffolded();
        let repaired = [
            ("temperature-max", "temperature_max"),
            ("2ndFloor", "x_2ndFloor"),
            ("a.b", "a_b"),
            ("a:b:c", "a:b_c"),
            ("_x", "x__x"),
            ("@context", "x__context"),
        ];

        assert_eq!(scaffolded.attributes(), repaired.map(|(_, written)| written));
        for (served, written) in repaired {
            // `_x` is an identifier a template reads by a dot; every other name needs brackets.
            let read = if served == "_x" {
                format!("{{{{ attributes.{served}.value }}}}")
            } else {
                format!("{{% if attributes['{served}'] %}}{{{{ attributes['{served}'].value }}}}{{% endif %}}")
            };
            assert_eq!(scaffolded.member(written), Some(&json!({"value": read})), "{served}");
        }
        assert_eq!(
            scaffolded.notes(),
            repaired.map(|(served, written)| format!("`Device`: `{served}` is no NGSI-LD name; it is written as `{written}`"))
        );
    }

    #[test]
    fn names_that_repair_to_one_name_are_told_apart() {
        let scaffolded = names_of_one_repair().scaffolded();

        assert_eq!(scaffolded.attributes(), ["a_b", "a_b_2"]);
        assert_eq!(
            scaffolded.notes(),
            [
                "`Device`: `a-b` is no NGSI-LD name; it is written as `a_b`",
                "`Device`: `a.b` repairs to the name of `a-b`; it is written as `a_b_2`"
            ]
        );
    }
}
