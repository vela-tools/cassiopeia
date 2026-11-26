/// What one node of the wizard's editing tree is built from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeShape {
    /// The source templates the user enters.
    Sourced,
    /// An object assembled from its children, each a member of it.
    Object,
    /// A choice among its children, the schema's `oneOf` options, of which the one the user maps is
    /// written in its place.
    OneOf,
}

impl NodeShape {
    /// Whether a node of this shape holds children, which the attribute list descends into, rather
    /// than source templates of its own.
    #[must_use]
    pub const fn is_container(self) -> bool {
        match self {
            NodeShape::Sourced => false,
            NodeShape::Object | NodeShape::OneOf => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::node_shape::NodeShape;

    #[test]
    fn an_object_and_a_choice_hold_children_and_a_sourced_node_does_not() {
        assert!(!NodeShape::Sourced.is_container());
        assert!(NodeShape::Object.is_container());
        assert!(NodeShape::OneOf.is_container());
    }
}
