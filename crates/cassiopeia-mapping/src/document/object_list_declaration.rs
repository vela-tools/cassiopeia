use crate::document::{item_source::ItemSource, template_form::TemplateForm};
use derive_where::derive_where;
use vec1::Vec1;

/// What a `ListRelationship`'s `objectList` is rendered from (ETSI GS CIM 009 v1.9.1 Table
/// 5.2.37-1).
#[derive_where(Debug, Clone, PartialEq)]
pub enum ObjectListDeclaration<F: TemplateForm> {
    /// One URI template in a list position: a whole expression whose value is an array gives one
    /// object per item.
    Template(F::Uri),
    /// One URI template per element, in order, each giving one object.
    Elements(Vec1<F::Uri>),
    /// One object per item of a list, each rendered from `object` with the item bound as `item`.
    Each {
        /// What the items are read from.
        items: ItemSource<F>,
        /// The URI template each object is rendered from.
        object: F::Uri,
    },
}
