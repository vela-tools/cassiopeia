use crate::document::{item_binding::ItemBinding, item_source::ItemSource, template_form::TemplateForm};
use derive_where::derive_where;
use getset::{CopyGetters, Getters};

/// The list an entity template produces one entity per item of.
#[derive_where(Debug, Clone, PartialEq)]
#[derive(CopyGetters, Getters)]
pub struct EachDeclaration<F: TemplateForm> {
    /// What the items are read from.
    #[getset(get = "pub")]
    items: ItemSource<F>,
    /// How each item is bound to the templates of its entity.
    #[getset(get_copy = "pub")]
    binding: ItemBinding,
}

impl<F: TemplateForm> EachDeclaration<F> {
    /// One entity per item `items` gives, bound as `binding` says.
    #[must_use]
    pub const fn new(items: ItemSource<F>, binding: ItemBinding) -> EachDeclaration<F> {
        EachDeclaration { items, binding }
    }
}
