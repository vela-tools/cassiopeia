use crate::{
    document::value_part::ValuePart,
    template::{
        CompiledTemplate,
        TemplateSource,
        uri::{
            compiled_uri_template::{CompiledUriForm, CompiledUriTemplate},
            uri_template::{UriForm, UriTemplate},
        },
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

    /// Whether the URI template `uri` names one URI for every record, rather than one each record
    /// renders.
    fn is_literal_uri(uri: &Self::Uri) -> bool;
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

    fn is_literal_uri(uri: &UriTemplate) -> bool {
        match uri.form() {
            UriForm::Literal(_) => true,
            UriForm::Whole(_) | UriForm::Composite(_) | UriForm::Rendered(_) => false,
        }
    }
}

impl TemplateForm for Compiled {
    type Template = CompiledTemplate;
    type Part = CompiledTemplate;
    type Uri = CompiledUriTemplate;

    fn is_literal_uri(uri: &CompiledUriTemplate) -> bool {
        match uri.form() {
            CompiledUriForm::Literal(_) => true,
            CompiledUriForm::Whole(_) | CompiledUriForm::Composite(_) | CompiledUriForm::Rendered(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        compilation_fixture::{compiled_uri, uri_template},
        document::template_form::{Compiled, TemplateForm, Written},
        template_site::TemplateSite,
    };
    use pretty_assertions::assert_eq;

    #[test]
    fn a_uri_without_template_syntax_is_literal_written_and_compiled_alike() {
        for (text, literal) in [
            ("urn:ngsi-ld:Dataset:gfs", true),
            ("urn:ngsi-ld:Dataset:{{ model }}", false),
            ("{{ dataset }}", false),
        ] {
            assert_eq!(Written::is_literal_uri(&uri_template(text)), literal, "{text}");
            assert_eq!(Compiled::is_literal_uri(&compiled_uri(text, TemplateSite::Id)), literal, "{text}");
        }
    }
}
