use crate::template::{template_name::TemplateName, template_namespaces::TemplateNamespaces, template_origin::TemplateOrigin};

/// A template registered with the Tera engine, with what a failure to resolve it is reported
/// against.
///
/// Tera knows the template only by its registration digest, and a value expression only in the
/// rewritten form it was registered as; neither is anything the author wrote. Keeping the template's
/// origin beside the name is what lets a failure on any record name the template and point at the
/// mapping document and key that declare it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredTemplate {
    /// The name the template is registered under in the Tera engine.
    pub name: TemplateName,
    /// The template as the mapping document wrote it, and where it is declared.
    pub origin: TemplateOrigin,
    /// The namespaces the template was compiled under, which decide what it is rendered with.
    pub namespaces: TemplateNamespaces,
}
