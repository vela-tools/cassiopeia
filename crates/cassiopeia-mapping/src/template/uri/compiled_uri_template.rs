use crate::{
    template::{
        CompiledTemplate,
        filter::direct_filter::DirectFilter,
        registered_template::RegisteredTemplate,
        template_namespaces::TemplateNamespaces,
        template_origin::TemplateOrigin,
        uri::insertion::Insertion,
    },
    template_location::TemplateLocation,
};
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
use cassiopeia_uri_template::uri_text::UriText;
use getset::{CopyGetters, Getters};
use vec1::Vec1;

/// A [`UriTemplate`](crate::template::uri::uri_template::UriTemplate) with every template it holds
/// compiled under its namespaces, ready to render per record.
///
/// The namespaces stay with the compiled template, because they also fix what a URI that cannot be
/// rendered costs: an identifier a mapping format v4 identity mints, which no record can repair,
/// fails its entity, where a URI a mapping format v5 author writes is judged by the member it fills.
#[derive(Debug, Clone, PartialEq, CopyGetters, Getters)]
pub struct CompiledUriTemplate {
    /// The form the template takes, compiled.
    #[getset(get = "pub")]
    form: CompiledUriForm,
    /// The namespaces the template reads.
    #[getset(get_copy = "pub")]
    namespaces: TemplateNamespaces,
    /// Where the template is declared, which a rendered text that is no URI is reported against, so
    /// the failures of two entity templates' identifiers are told apart.
    #[getset(get = "pub")]
    location: TemplateLocation,
}

impl CompiledUriTemplate {
    /// The template of the compiled `form`, reading `namespaces`, declared at `location`.
    #[must_use]
    pub const fn new(form: CompiledUriForm, namespaces: TemplateNamespaces, location: TemplateLocation) -> CompiledUriTemplate {
        CompiledUriTemplate { form, namespaces, location }
    }
}

/// The form a compiled URI template takes.
#[derive(Debug, Clone, PartialEq)]
pub enum CompiledUriForm {
    /// The one URI a literal template names.
    Literal(NgsiLdUri),
    /// The one expression whose value is the URI.
    Whole(CompiledTemplate),
    /// The parts a composite template assembles.
    Composite(Vec1<CompiledUriPart>),
    /// A template the engine renders whole, registered with the encoding rule as its escape.
    Rendered(RegisteredTemplate),
}

/// One part of a compiled composite URI template.
#[derive(Debug, Clone, PartialEq)]
pub enum CompiledUriPart {
    /// Literal text, kept verbatim.
    Literal(UriText),
    /// One expression and how its value is inserted.
    Expression {
        /// The expression, compiled.
        template: CompiledTemplate,
        /// How its value is inserted.
        insertion: Insertion,
    },
    /// A filter section: the filter, and the templates joined into the text it filters.
    Section {
        /// The section's filter.
        filter: DirectFilter,
        /// The templates joined into the section's text, compiled.
        body: Vec1<CompiledTemplate>,
        /// The section as the mapping document wrote it, and where it is declared, which a value the
        /// filter refuses, or gives that is no text, is reported against.
        origin: TemplateOrigin,
    },
}
