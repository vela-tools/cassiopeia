use crate::template::{CompiledTemplate, TemplateSource};
use getset::Getters;
use vec1::Vec1;

/// One compiled `scope` template, beside the template as the mapping document wrote it.
///
/// A record can be refused for what its scope template reads, such as a boolean field whose JSON
/// rendering is no scope the source meant; the refusal names the template as written, which the
/// compiled form no longer holds for a field reference or a concatenation.
#[derive(Debug, Clone, PartialEq, Getters)]
#[getset(get = "pub")]
pub struct CompiledScopeTemplate {
    /// The template exactly as the mapping document wrote it.
    source: TemplateSource,
    /// The template's compiled form.
    compiled: CompiledTemplate,
}

impl CompiledScopeTemplate {
    /// The template `source`, compiled as `compiled`.
    #[must_use]
    pub const fn new(source: TemplateSource, compiled: CompiledTemplate) -> CompiledScopeTemplate {
        CompiledScopeTemplate { source, compiled }
    }
}

/// An entity template's compiled `scope` (ETSI GS CIM 009 v1.9.1 clause 4.18): its templates, in
/// declaration order.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledScope(Vec1<CompiledScopeTemplate>);

impl CompiledScope {
    /// The scope the compiled `templates` give.
    #[must_use]
    pub const fn new(templates: Vec1<CompiledScopeTemplate>) -> CompiledScope {
        CompiledScope(templates)
    }

    /// The templates, in declaration order.
    #[must_use]
    pub const fn templates(&self) -> &Vec1<CompiledScopeTemplate> {
        &self.0
    }
}
