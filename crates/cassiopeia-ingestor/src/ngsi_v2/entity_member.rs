use cassiopeia_ngsi_v2::{attribute_name::AttributeName, entity::builtin_attribute::BuiltinAttribute};
use serde_json::{Map, Value};

/// Where a member of an entity goes in its record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MemberPlace {
    /// Into the record's `entity`, as its value: a builtin attribute.
    Entity,
    /// Into the record's `attributes`, whole: a user's attribute.
    Attributes,
}

/// Where the member named `name`, read as `attribute`, goes in its entity's record: a builtin
/// attribute, told from a user's attribute of the same name as [`BuiltinAttribute::of_member`]
/// tells them, into the entity, and any other member into the attributes.
pub(super) fn member_place(name: &AttributeName, attribute: &Map<String, Value>) -> MemberPlace {
    match BuiltinAttribute::of_member(name, attribute) {
        Some(_) => MemberPlace::Entity,
        None => MemberPlace::Attributes,
    }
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
