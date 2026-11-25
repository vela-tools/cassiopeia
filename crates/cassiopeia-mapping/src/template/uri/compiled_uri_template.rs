use crate::template::{CompiledTemplate, filter::direct_filter::DirectFilter, registered_template::RegisteredTemplate, uri::insertion::Insertion};
use cassiopeia_uri_template::{rendered_uri::RenderedUri, uri_text::UriText};
use vec1::Vec1;

/// A [`UriTemplate`](crate::template::uri::uri_template::UriTemplate) with every template it holds
/// compiled under its namespaces, ready to render per record.
#[derive(Debug, Clone, PartialEq)]
pub enum CompiledUriTemplate {
    /// The one URI a literal template names.
    Literal(RenderedUri),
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
    },
}
