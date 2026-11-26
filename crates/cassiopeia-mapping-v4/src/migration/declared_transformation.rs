//! What the v4 document declared beyond what its lowering keeps: whether a declaration names a
//! `transformation`, and the relationships of a synthetic entity, which the lowering leaves out.

use crate::attribute::{Attribute, Attributes};
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, attribute_qualifier::AttributeQualifier, name::NameBuf};
use strum::IntoEnumIterator;

/// Whether the v4 attribute a declaration is lowered from names a `transformation`, which tells a
/// `Property` read as text by default from one read as text by declaration.
pub(crate) fn declares_transformation(attribute: Option<&Attribute>) -> bool {
    attribute.is_some_and(|attribute| attribute.transformation().is_some())
}

/// The sub-attribute `name` the v4 attribute declares under its `properties`.
pub(crate) fn sub_attribute<'m>(attribute: Option<&'m Attribute>, name: &NameBuf) -> Option<&'m Attribute> {
    attribute?.properties().as_ref()?.get(name)
}

/// The relationships among `attributes`, a synthetic entity's, and among their sub-attributes, each
/// as the names of its path from the entity, in document order. v4 builds no object for any of
/// them, so the lowering leaves each out.
pub(crate) fn inert_relationships(attributes: &Attributes) -> Vec<Vec<&NameBuf>> {
    let mut found = Vec::new();
    collect_relationships(attributes, &[], &mut found);
    found
}

/// Gathers into `found` the relationships among `attributes`, held beneath the names `owners`.
fn collect_relationships<'m>(attributes: &'m Attributes, owners: &[&'m NameBuf], found: &mut Vec<Vec<&'m NameBuf>>) {
    for (name, attribute) in attributes {
        if AttributeQualifier::iter().any(|qualifier| name.as_str() == <&str>::from(qualifier)) {
            continue;
        }
        let mut path = owners.to_vec();
        path.push(name);
        if matches!(attribute.kind(), NgsiLdAttributeKind::Relationship | NgsiLdAttributeKind::ListRelationship) {
            found.push(path);
        } else if let Some(properties) = attribute.properties() {
            collect_relationships(properties, &path, found);
        }
    }
}
