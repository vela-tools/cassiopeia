pub mod conversion_error;
pub mod declaration_building;
pub mod document_building;
pub mod editor_reading;
pub mod editor_role;
pub mod mapped_tree;
pub mod node_shape;
pub mod printed_mapping;
pub mod relationship_building;
pub mod value_building;

use crate::{
    editor::{editor_reading::EditorReading, node_shape::NodeShape},
    screen::wizard::editor_key::EditorKey,
};
use cassiopeia_geometry::geometry::GeometryKind;
use cassiopeia_mapping::template::TemplateSource;
use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
use indexmap::IndexMap;

/// One attribute as the wizard edits it, before it becomes a mapping document.
///
/// This is deliberately not a declaration of the mapping model. A mapping's attributes are keyed by
/// validated NGSI-LD names, but the wizard's editing tree carries synthetic keys for `oneOf` choices
/// such as `Option 1 - GeoJSON Point`, which are no attribute names, and the text the user typed for
/// a relationship's target. The editing tree therefore keys nodes by [`EditorKey`] and only becomes
/// the model, with its names and target models validated, when the mapping is saved (see
/// [`document_building`]).
#[derive(Debug, Clone, PartialEq)]
pub struct EditorAttribute {
    /// The NGSI-LD attribute type this will produce.
    pub attribute_type: NgsiLdAttributeKind,
    /// What the attribute is built from: its source templates, or its children.
    pub shape: NodeShape,
    /// How its value is read.
    pub reading: EditorReading,
    /// The geometry type a value read as a geometry is built as, or `None` to keep the geometry's
    /// own type.
    pub geometry: Option<GeometryKind>,
    /// The source templates the user has entered, in order; none until the attribute is mapped.
    pub source: Vec<TemplateSource>,
    /// The children of an object or a `oneOf` choice, keyed by their editing-tree key.
    pub children: IndexMap<EditorKey, EditorAttribute>,
    /// The target model the user typed for a relationship, validated only when the mapping is
    /// saved.
    pub target_entity: Option<String>,
}

impl EditorAttribute {
    /// An attribute of `attribute_type` and `shape`, read as `reading`, with no geometry type, no
    /// source, no children and no target.
    #[must_use]
    pub fn new(attribute_type: NgsiLdAttributeKind, shape: NodeShape, reading: EditorReading) -> EditorAttribute {
        EditorAttribute {
            attribute_type,
            shape,
            reading,
            geometry: None,
            source: Vec::new(),
            children: IndexMap::new(),
            target_entity: None,
        }
    }

    /// Whether this attribute holds children rather than source templates of its own.
    #[must_use]
    pub const fn is_container(&self) -> bool {
        self.shape.is_container()
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::{EditorAttribute, editor_reading::EditorReading, node_shape::NodeShape};
    use cassiopeia_mapping::template::TemplateSource;
    use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_new_attribute_has_no_source_children_geometry_or_target() {
        let attribute = EditorAttribute::new(NgsiLdAttributeKind::Property, NodeShape::Sourced, EditorReading::AsRead);

        assert_eq!(attribute.source, Vec::<TemplateSource>::new());
        assert!(attribute.children.is_empty());
        assert!(attribute.geometry.is_none());
        assert!(attribute.target_entity.is_none());
        assert!(!attribute.is_container());
    }

    #[test]
    fn an_object_and_a_choice_are_containers() {
        for shape in [NodeShape::Object, NodeShape::OneOf] {
            assert!(EditorAttribute::new(NgsiLdAttributeKind::Property, shape, EditorReading::AsRead).is_container());
        }
    }
}
