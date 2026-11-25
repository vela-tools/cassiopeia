use crate::{
    document::value_part::ValuePart,
    template::{
        CompiledTemplate,
        TemplateSource,
        uri::{compiled_uri_template::CompiledUriTemplate, uri_template::UriTemplate},
    },
};
use std::fmt::Debug;

/// What the templates of a mapping model are held as: as the document wrote them, or compiled.
///
/// The declarations of a mapping have one shape whether their templates are written or compiled, so
/// each declaration type is defined once, over its form. A document is read into the [`Written`]
/// form, and compiling it gives the [`Compiled`] form every pipeline stage reads, in which no
/// template is left to compile.
pub trait TemplateForm {
    /// One template.
    type Template: Debug + Clone + PartialEq;
    /// One part of a list-form value.
    type Part: Debug + Clone + PartialEq;
    /// A URI template.
    type Uri: Debug + Clone + PartialEq;
}

/// The form a mapping document is read into: every template as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written;

/// The form every pipeline stage reads: every template compiled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Compiled;

impl TemplateForm for Written {
    type Template = TemplateSource;
    type Part = ValuePart;
    type Uri = UriTemplate;
}

impl TemplateForm for Compiled {
    type Template = CompiledTemplate;
    type Part = CompiledTemplate;
    type Uri = CompiledUriTemplate;
}
