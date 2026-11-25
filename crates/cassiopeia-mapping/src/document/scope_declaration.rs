use crate::template::TemplateSource;
use vec1::Vec1;

/// An entity template's `scope` (ETSI GS CIM 009 v1.9.1 clause 4.18): one or more templates, each
/// giving a scope, or, when it reads a list whole, one per item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeDeclaration(Vec1<TemplateSource>);

impl ScopeDeclaration {
    /// The scope the templates `templates` give.
    #[must_use]
    pub const fn new(templates: Vec1<TemplateSource>) -> ScopeDeclaration {
        ScopeDeclaration(templates)
    }

    /// The templates, in declaration order.
    #[must_use]
    pub const fn templates(&self) -> &Vec1<TemplateSource> {
        &self.0
    }
}
