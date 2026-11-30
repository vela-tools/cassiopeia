use crate::template::filter::direct_filter::DirectFilter;
use cassiopeia_ngsi_ld::entity::invalid_uri::InvalidUri;
use cassiopeia_uri_template::literal_error::LiteralError;
use thiserror::Error;

/// Why the text of a URI template can never render a URI, found when the mapping is loaded.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum UriTemplateError {
    /// A template with no template syntax is not a URI.
    #[error("The literal URI template `{template}` is no URI")]
    LiteralNotUri {
        /// The template as written.
        template: Box<str>,
        /// Why it is no URI.
        #[source]
        source: InvalidUri,
    },

    /// The literal text of a composite template holds text that is no URI text.
    #[error("The literal text of the URI template `{template}` is no URI text")]
    LiteralText {
        /// The template as written.
        template: Box<str>,
        /// What in it is no URI text.
        #[source]
        source: LiteralError,
    },

    /// A section's filter gives a value no URI is made of, an array, an object or a boolean, for
    /// every text it is given.
    #[error("The `{filter}` section of the URI template `{template}` gives no text to insert into a URI")]
    SectionGivesNoText {
        /// The template as written.
        template: Box<str>,
        /// The section's filter.
        filter: DirectFilter,
    },
}
