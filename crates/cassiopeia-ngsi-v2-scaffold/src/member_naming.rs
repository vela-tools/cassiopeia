use crate::{
    error::ScaffoldError,
    name_allocation::{Candidate, allocate},
    name_repair::{RepairedName, repaired_name},
    reservation::{NamingLevel, Reservation},
};
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, name::NameBuf};

/// The name one attribute, or one metadata, is written under, and why it is not its served name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberNaming<'s> {
    /// The name.
    pub name: NameBuf,
    /// Whether the served name is no NGSI-LD name and was repaired.
    pub repaired: bool,
    /// Why the name is followed by `_`, if it is.
    pub reservation: Option<Reservation>,
    /// The served name that took the name first, when this one had to be numbered.
    pub collided_with: Option<&'s str>,
}

/// The names the members `members`, each a served name with the type of its declaration, are
/// written under at `level`, in their order: each repaired, followed by `_` where the mapping reader
/// keeps the name, and numbered where two served names give one name.
///
/// # Errors
/// Returns [`ScaffoldError::Name`] for a name the rules make no NGSI-LD name, which they never do.
pub fn name_members<'s>(level: NamingLevel, members: &[(&'s str, NgsiLdAttributeKind)]) -> Result<Vec<MemberNaming<'s>>, ScaffoldError> {
    let mut asked = Vec::with_capacity(members.len());
    let mut candidates = Vec::with_capacity(members.len());
    for &(served, kind) in members {
        let repaired = repaired_name(served)?;
        let reservation = level.reservation(repaired.name(), kind);
        let (text, kept) = match (&repaired, reservation) {
            (RepairedName::Kept(name), None) => (name.to_string(), true),
            (RepairedName::Repaired(name), None) => (name.to_string(), false),
            (RepairedName::Kept(name) | RepairedName::Repaired(name), Some(_)) => (format!("{name}_"), false),
        };
        asked.push((matches!(repaired, RepairedName::Repaired(_)), reservation));
        candidates.push(Candidate { served, text, kept });
    }
    allocate(candidates)
        .into_iter()
        .zip(asked)
        .zip(members)
        .map(|((allocated, (repaired, reservation)), (served, _))| {
            Ok(MemberNaming {
                name: NameBuf::new(allocated.text).map_err(|source| ScaffoldError::Name {
                    served: (*served).into(),
                    source,
                })?,
                repaired,
                reservation,
                collided_with: allocated.collided_with,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::{
        member_naming::name_members,
        reservation::{NamingLevel, Reservation},
        test_cases::{illegal_names, legal_names, names_of_one_repair},
    };
    use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn a_name_is_repaired_reserved_and_numbered_where_it_has_to_be() {
        let named = name_members(
            NamingLevel::Entity,
            &[
                ("NO2", NgsiLdAttributeKind::Property),
                ("temperature-max", NgsiLdAttributeKind::Property),
                ("scope", NgsiLdAttributeKind::Property),
                ("a-b", NgsiLdAttributeKind::Property),
                ("a.b", NgsiLdAttributeKind::Property),
            ],
        )
        .unwrap();

        assert_eq!(
            named.iter().map(|naming| naming.name.as_str()).collect::<Vec<_>>(),
            ["NO2", "temperature_max", "scope_", "a_b", "a_b_2"]
        );
        assert_eq!(named[2].reservation, Some(Reservation::EntityMember));
        assert!(named[1].repaired && !named[0].repaired);
        assert_eq!(named[4].collided_with, Some("a-b"));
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
