use crate::ngsi_v2::attribute_member::METADATA_MEMBER;
use cassiopeia_ngsi_v2::attribute_name::AttributeName;
use serde_json::{Map, Value};

/// The builtin attributes a broker serves a user's attribute of the same name in place of.
///
/// A broker stores every attribute a user writes with the builtin metadata `dateCreated` and
/// `dateModified`, and serves a builtin with none, so of the members of these names, one with
/// metadata is the user's attribute and one without is the builtin.
const SHADOWED_BUILTINS: [&str; 3] = ["servicePath", "dateCreated", "dateModified"];

/// The builtin attribute that is the entity's own whatever metadata it carries, since the broker keeps
/// it as an attribute the user sets.
const DATE_EXPIRES: &str = "dateExpires";

/// Where a member of an entity goes in its record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MemberPlace {
    /// Into the record's `entity`, as its value: a builtin attribute.
    Entity,
    /// Into the record's `attributes`, whole: a user's attribute.
    Attributes,
}

/// Where the member named `name`, read as `attribute`, goes in its entity's record.
pub(super) fn member_place(name: &AttributeName, attribute: &Map<String, Value>) -> MemberPlace {
    let name = name.as_str();
    let builtin = name == DATE_EXPIRES || (SHADOWED_BUILTINS.contains(&name) && !attribute.contains_key(METADATA_MEMBER));
    if builtin { MemberPlace::Entity } else { MemberPlace::Attributes }
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::entity_member::{MemberPlace, member_place};
    use cassiopeia_ngsi_v2::attribute_name::AttributeName;
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};

    fn attribute(value: Value) -> Map<String, Value> {
        let Value::Object(members) = value else {
            panic!("expected an object");
        };
        members
    }

    #[test]
    fn a_builtin_without_metadata_is_the_entitys() {
        for name in ["servicePath", "dateCreated", "dateModified", "dateExpires"] {
            assert_eq!(
                member_place(&AttributeName::from(name.to_owned()), &attribute(json!({"type": "DateTime", "value": "x"}))),
                MemberPlace::Entity,
                "{name}"
            );
        }
    }

    #[test]
    fn a_users_attribute_named_like_a_builtin_is_an_attribute() {
        let stored = attribute(json!({"type": "DateTime", "value": "2050-01-01T00:00:00.000Z", "metadata": {"dateCreated": {}, "dateModified": {}}}));

        for name in ["servicePath", "dateCreated", "dateModified"] {
            assert_eq!(member_place(&AttributeName::from(name.to_owned()), &stored), MemberPlace::Attributes, "{name}");
        }
    }

    #[test]
    fn date_expires_is_the_entitys_whatever_its_metadata() {
        let stored = attribute(json!({"type": "DateTime", "value": "x", "metadata": {"dateCreated": {}, "dateModified": {}}}));

        assert_eq!(member_place(&AttributeName::from("dateExpires".to_owned()), &stored), MemberPlace::Entity);
    }

    #[test]
    fn any_other_member_is_an_attribute() {
        for name in ["NO2", "id_", "DateModified", "location"] {
            assert_eq!(
                member_place(&AttributeName::from(name.to_owned()), &attribute(json!({"type": "Text"}))),
                MemberPlace::Attributes,
                "{name}"
            );
        }
    }
}
