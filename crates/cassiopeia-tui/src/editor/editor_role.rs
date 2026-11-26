use crate::editor::editor_reading::{EditorReading, offered, offered_to_members};
use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;

/// What one node of the editing tree is written as: an attribute of the entity, its declaration
/// typed and read as its type admits, or a member of an object, a value read through an `as_*`
/// filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditorRole {
    /// An attribute of the entity.
    Attribute,
    /// A member of an object assembled from its members.
    Member,
}

impl EditorRole {
    /// The readings a node of `kind` in this role is offered: those its type admits for an
    /// attribute, and every reading an `as_*` filter applies for a member, whose type is never
    /// written.
    #[must_use]
    pub fn offered(self, kind: NgsiLdAttributeKind) -> Vec<EditorReading> {
        match self {
            EditorRole::Attribute => offered(kind),
            EditorRole::Member => offered_to_members(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::{
        editor_reading::{EditorReading, offered_to_members},
        editor_role::EditorRole,
    };
    use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
    use pretty_assertions::assert_eq;

    #[test]
    fn an_attribute_is_offered_what_its_type_admits_and_a_member_every_filter() {
        assert_eq!(EditorRole::Attribute.offered(NgsiLdAttributeKind::Relationship), [EditorReading::AsRead]);
        assert_eq!(EditorRole::Member.offered(NgsiLdAttributeKind::Relationship), offered_to_members());
    }
}
