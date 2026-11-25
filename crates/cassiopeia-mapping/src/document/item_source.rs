use crate::document::template_form::TemplateForm;
use derive_where::derive_where;
use vec1::Vec1;

/// What the items of an `each` list are read from.
#[derive_where(Debug, Clone, PartialEq)]
pub enum ItemSource<F: TemplateForm> {
    /// One template whose value is the list: an array gives one item per element, and any other
    /// value one item.
    Template(F::Template),
    /// The identifier tokens of the templates' combined output, split by the rule of the `tokens`
    /// filter, as a mapping format v4 `ListRelationship` splits its `source`.
    ///
    /// Exists for mapping format v4 only, and is removed with it.
    V4Tokens(Vec1<F::Template>),
}
