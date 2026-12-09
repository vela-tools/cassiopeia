use crate::{
    attribute_name::AttributeName,
    served_member::{METADATA_MEMBER, VALUE_MEMBER},
};
use serde_json::{Map, Value};
use std::str::FromStr;
use strum::{Display, EnumIter, EnumString, IntoStaticStr};

/// An attribute a broker keeps for every entity, served when a request's `attrs` names it, in the
/// order a request names them.
///
/// A broker stores every attribute a user writes with the builtin metadata `dateCreated` and
/// `dateModified`, and serves a builtin attribute, which it makes up for the answer, with none. A user
/// may store an attribute named like a builtin, and the broker serves it in the builtin's place,
/// while it still filters and orders by the builtin. So of the members of these names, one that
/// carries metadata is the user's attribute, and one without is the builtin. `dateExpires` is the
/// exception: the broker keeps it as an attribute the user sets, so it is the entity's whatever its
/// metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, EnumString, EnumIter, IntoStaticStr)]
#[strum(serialize_all = "camelCase")]
pub enum BuiltinAttribute {
    /// When the entity was created.
    DateCreated,
    /// When the entity was last modified.
    DateModified,
    /// When the broker removes the entity.
    DateExpires,
    /// The service path the entity is stored under.
    ServicePath,
}

impl BuiltinAttribute {
    /// The member's name, as a broker serves it.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.into()
    }

    /// The builtin attribute the member `name` of an entity, served as `member`, is, or `None` for a
    /// user's attribute.
    #[must_use]
    pub fn of_member(name: &AttributeName, member: &Map<String, Value>) -> Option<BuiltinAttribute> {
        BuiltinAttribute::from_str(name.as_str()).ok().filter(|builtin| builtin.is_served_as(member))
    }

    /// This builtin attribute as `entity` serves it, or `None` when the entity serves no member of
    /// its name, a member that is no object, or a user's attribute in its place.
    #[must_use]
    pub fn served_in(self, entity: &Map<String, Value>) -> Option<&Map<String, Value>> {
        entity.get(self.name()).and_then(Value::as_object).filter(|member| self.is_served_as(member))
    }

    /// The text value of this builtin attribute as `entity` serves it, or `None` when the entity
    /// serves no such builtin, or one whose value is no text.
    #[must_use]
    pub fn served_text(self, entity: &Map<String, Value>) -> Option<&str> {
        self.served_in(entity).and_then(|member| member.get(VALUE_MEMBER)).and_then(Value::as_str)
    }

    /// Whether `entity` serves a user's attribute in this builtin's place: a member of its name that
    /// is an object and carries metadata.
    #[must_use]
    pub fn shadowed_in(self, entity: &Map<String, Value>) -> bool {
        entity
            .get(self.name())
            .and_then(Value::as_object)
            .is_some_and(|member| !self.is_served_as(member))
    }

    /// Whether `member`, served under this builtin's name, is the builtin rather than a user's
    /// attribute.
    fn is_served_as(self, member: &Map<String, Value>) -> bool {
        match self {
            BuiltinAttribute::DateExpires => true,
            BuiltinAttribute::DateCreated | BuiltinAttribute::DateModified | BuiltinAttribute::ServicePath => !carries_metadata(member),
        }
    }
}

/// Whether `member` carries metadata: a `metadata` member that is neither `null` nor an empty object.
fn carries_metadata(member: &Map<String, Value>) -> bool {
    member.get(METADATA_MEMBER).is_some_and(|metadata| match metadata {
        Value::Null => false,
        Value::Object(metadata) => !metadata.is_empty(),
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => true,
    })
}

#[cfg(test)]
mod tests {
    use crate::{attribute_name::AttributeName, entity::builtin_attribute::BuiltinAttribute};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};
    use strum::IntoEnumIterator;

    fn member(value: Value) -> Map<String, Value> {
        let Value::Object(members) = value else {
            panic!("expected an object");
        };
        members
    }

    fn of_member(name: &str, served: Value) -> Option<BuiltinAttribute> {
        BuiltinAttribute::of_member(&AttributeName::from(name.to_owned()), &member(served))
    }

    #[test]
    fn the_builtins_are_named_in_the_order_a_request_names_them() {
        let names: Vec<&str> = BuiltinAttribute::iter().map(BuiltinAttribute::name).collect();

        assert_eq!(names, ["dateCreated", "dateModified", "dateExpires", "servicePath"]);
    }

    #[test]
    fn a_builtin_without_metadata_is_the_entitys() {
        for name in ["servicePath", "dateCreated", "dateModified", "dateExpires"] {
            assert_eq!(
                of_member(name, json!({"type": "DateTime", "value": "x"})).map(BuiltinAttribute::name),
                Some(name),
                "{name}"
            );
        }
    }

    #[test]
    fn a_builtin_served_with_empty_or_null_metadata_is_the_entitys() {
        for metadata in [json!({}), Value::Null] {
            assert_eq!(
                of_member("dateCreated", json!({"type": "DateTime", "value": "x", "metadata": metadata})),
                Some(BuiltinAttribute::DateCreated)
            );
        }
    }

    #[test]
    fn a_users_attribute_named_like_a_builtin_is_an_attribute() {
        let stored = json!({"type": "DateTime", "value": "2050-01-01T00:00:00.000Z", "metadata": {"dateCreated": {}, "dateModified": {}}});

        for name in ["servicePath", "dateCreated", "dateModified"] {
            assert_eq!(of_member(name, stored.clone()), None, "{name}");
        }
    }

    #[test]
    fn date_expires_is_the_entitys_whatever_its_metadata() {
        let stored = json!({"type": "DateTime", "value": "x", "metadata": {"dateCreated": {}, "dateModified": {}}});

        assert_eq!(of_member("dateExpires", stored), Some(BuiltinAttribute::DateExpires));
    }

    #[test]
    fn any_other_member_is_an_attribute() {
        for name in ["NO2", "id_", "DateModified", "location"] {
            assert_eq!(of_member(name, json!({"type": "Text"})), None, "{name}");
        }
    }

    #[test]
    fn a_builtin_is_found_in_its_entity_only_where_the_entity_serves_it() {
        let entity = member(json!({
            "id": "a",
            "type": "T",
            "dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z", "metadata": {}},
            "servicePath": {"type": "Text", "value": "/A", "metadata": {"dateCreated": {}}},
            "dateModified": "2026-11-02T08:00:00.000Z"
        }));

        assert_eq!(
            BuiltinAttribute::DateCreated.served_in(&entity).map(|member| &member["value"]),
            Some(&json!("2026-11-02T08:00:00.000Z"))
        );
        assert_eq!(BuiltinAttribute::ServicePath.served_in(&entity), None, "a user's servicePath");
        assert_eq!(BuiltinAttribute::DateModified.served_in(&entity), None, "a member that is no object");
        assert_eq!(BuiltinAttribute::DateExpires.served_in(&entity), None, "no member");
    }

    #[test]
    fn a_builtin_is_shadowed_only_where_a_users_attribute_of_its_name_is_served() {
        let entity = member(json!({
            "id": "a",
            "type": "T",
            "dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z", "metadata": {}},
            "servicePath": {"type": "Text", "value": "/A", "metadata": {"dateCreated": {}}},
            "dateModified": "2026-11-02T08:00:00.000Z",
            "dateExpires": {"type": "DateTime", "value": "x", "metadata": {"dateCreated": {}}}
        }));

        assert!(BuiltinAttribute::ServicePath.shadowed_in(&entity), "a user's servicePath");
        assert!(!BuiltinAttribute::DateCreated.shadowed_in(&entity), "the builtin");
        assert!(!BuiltinAttribute::DateModified.shadowed_in(&entity), "a member that is no object");
        assert!(!BuiltinAttribute::DateExpires.shadowed_in(&entity), "always the entity's");
        assert!(
            !BuiltinAttribute::ServicePath.shadowed_in(&member(json!({"id": "a", "type": "T"}))),
            "no member"
        );
    }
}
