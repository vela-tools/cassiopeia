use crate::{
    editor::{EditorAttribute, node_shape::NodeShape},
    screen::wizard::editor_key::EditorKey,
};
use cassiopeia_mapping::template::TemplateSource;
use indexmap::IndexMap;
use vec1::Vec1;

/// The attributes of the editing tree that will be written, borrowed from it, keyed as the tree
/// keys them, in its order.
pub type MappedTree<'e> = IndexMap<&'e EditorKey, MappedAttribute<'e>>;

/// One attribute that will be written: the attribute, or the `oneOf` option the user mapped in its
/// place, and what its value is built from.
#[derive(Debug, Clone, PartialEq)]
pub struct MappedAttribute<'e> {
    /// The attribute, or the option chosen in its place.
    pub attribute: &'e EditorAttribute,
    /// What its value is built from.
    pub value: MappedValue<'e>,
}

/// What the value of one attribute that will be written is built from.
#[derive(Debug, Clone, PartialEq)]
pub enum MappedValue<'e> {
    /// The source templates, in the order the user entered them.
    Parts(Vec1<&'e TemplateSource>),
    /// The members of an object, each built the same way.
    Members(MappedTree<'e>),
}

/// Reduces the editing tree to the attributes that will be written.
///
/// An attribute read from its source survives only once it has a source template. An object
/// survives with the members that do, and disappears when none does. A `oneOf` choice is collapsed
/// to the option the user mapped: the wizard presents each `oneOf` option as its own child, but a
/// mapping document records one concrete shape, so the first mapped option is written in the
/// choice's place and its siblings are dropped.
#[must_use]
pub fn filter_mapped(attributes: &IndexMap<EditorKey, EditorAttribute>) -> MappedTree<'_> {
    attributes.iter().filter_map(|(key, attribute)| Some((key, mapped(attribute)?))).collect()
}

/// The option of a `oneOf` choice the user mapped, the first in declaration order, or `None` when
/// no option is mapped.
#[must_use]
pub fn selected_option(choice: &EditorAttribute) -> Option<MappedAttribute<'_>> {
    choice
        .children
        .iter()
        .filter(|(key, _)| key.is_one_of_option())
        .find_map(|(_, option)| mapped(option))
}

/// `attribute` as it will be written, or `None` when nothing of it is mapped.
fn mapped(attribute: &EditorAttribute) -> Option<MappedAttribute<'_>> {
    match attribute.shape {
        NodeShape::Sourced => Vec1::try_from_vec(attribute.source.iter().collect()).ok().map(|parts| MappedAttribute {
            attribute,
            value: MappedValue::Parts(parts),
        }),
        NodeShape::Object => {
            let members = filter_mapped(&attribute.children);
            (!members.is_empty()).then_some(MappedAttribute {
                attribute,
                value: MappedValue::Members(members),
            })
        }
        NodeShape::OneOf => selected_option(attribute),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        editor::{
            EditorAttribute,
            editor_reading::EditorReading,
            mapped_tree::{MappedValue, filter_mapped},
            node_shape::NodeShape,
        },
        screen::wizard::editor_key::EditorKey,
    };
    use cassiopeia_mapping::template::TemplateSource;
    use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
    use indexmap::IndexMap;
    use pretty_assertions::assert_eq;

    fn field(name: &str) -> EditorKey {
        EditorKey::SchemaField(name.to_string())
    }

    fn option(index: u32, title: &str) -> EditorKey {
        EditorKey::OneOfOption {
            index,
            title: title.to_string(),
        }
    }

    fn unmapped(kind: NgsiLdAttributeKind) -> EditorAttribute {
        EditorAttribute::new(kind, NodeShape::Sourced, EditorReading::AsRead)
    }

    fn mapped_leaf(kind: NgsiLdAttributeKind, source: &str) -> EditorAttribute {
        let mut attribute = unmapped(kind);
        attribute.source = vec![TemplateSource::new(source)];
        attribute
    }

    fn parts<'e>(value: &MappedValue<'e>) -> Vec<&'e str> {
        match value {
            MappedValue::Parts(parts) => parts.iter().map(|part| part.as_str()).collect(),
            MappedValue::Members(_) => Vec::new(),
        }
    }

    #[test]
    fn a_mapped_leaf_survives_filtering_and_an_unmapped_one_is_dropped() {
        let mut tree = IndexMap::new();
        tree.insert(field("mapped"), mapped_leaf(NgsiLdAttributeKind::Property, "{{ field }}"));
        tree.insert(field("unmapped"), unmapped(NgsiLdAttributeKind::Property));

        let filtered = filter_mapped(&tree);

        assert_eq!(filtered.keys().map(ToString::to_string).collect::<Vec<_>>(), ["mapped"]);
        assert_eq!(parts(&filtered[&field("mapped")].value), ["{{ field }}"]);
    }

    #[test]
    fn a_oneof_choice_collapses_to_its_mapped_option() {
        let mut choice = EditorAttribute::new(NgsiLdAttributeKind::Property, NodeShape::OneOf, EditorReading::AsRead);
        choice.children.insert(option(1, "Point"), unmapped(NgsiLdAttributeKind::GeoProperty));
        choice
            .children
            .insert(option(2, "Address"), mapped_leaf(NgsiLdAttributeKind::GeoProperty, "{{ geojson }}"));
        let mut tree = IndexMap::new();
        tree.insert(field("location"), choice);

        let filtered = filter_mapped(&tree);
        let collapsed = &filtered[&field("location")];

        assert_eq!(collapsed.attribute.attribute_type, NgsiLdAttributeKind::GeoProperty);
        assert_eq!(parts(&collapsed.value), ["{{ geojson }}"]);
    }

    #[test]
    fn a_oneof_choice_with_no_mapped_option_disappears() {
        let mut choice = EditorAttribute::new(NgsiLdAttributeKind::Property, NodeShape::OneOf, EditorReading::AsRead);
        choice.children.insert(option(1, "Point"), unmapped(NgsiLdAttributeKind::GeoProperty));
        let mut tree = IndexMap::new();
        tree.insert(field("location"), choice);

        assert!(filter_mapped(&tree).is_empty());
    }

    #[test]
    fn an_object_keeps_its_mapped_members_and_an_empty_object_disappears() {
        let mut address = EditorAttribute::new(NgsiLdAttributeKind::Property, NodeShape::Object, EditorReading::AsRead);
        address
            .children
            .insert(field("streetAddress"), mapped_leaf(NgsiLdAttributeKind::Property, "{{ street }}"));
        address.children.insert(field("postalCode"), unmapped(NgsiLdAttributeKind::Property));
        let empty = EditorAttribute::new(NgsiLdAttributeKind::Property, NodeShape::Object, EditorReading::AsRead);
        let mut tree = IndexMap::new();
        tree.insert(field("address"), address);
        tree.insert(field("contactPoint"), empty);

        let filtered = filter_mapped(&tree);

        assert_eq!(filtered.keys().map(ToString::to_string).collect::<Vec<_>>(), ["address"]);
        let MappedValue::Members(members) = &filtered[&field("address")].value else {
            panic!("an object is built from its members");
        };
        assert_eq!(members.keys().map(ToString::to_string).collect::<Vec<_>>(), ["streetAddress"]);
    }
}
