use crate::{
    reading::value_refusal::ValueRefusal,
    template::{TemplateSource, error::TemplateError, filter::direct_filter::DirectFilter},
};
use cassiopeia_ngsi_ld::entity::invalid_uri::InvalidUri;
use cassiopeia_uri_template::non_text_shape::NonTextShape;
use thiserror::Error;

/// Why a URI template gives no URI for one record, beyond resolving to nothing.
#[derive(Debug, Error)]
pub enum UriFailure {
    /// A template the URI template is made of fails to render. The template's own error names its
    /// declaration and mapping document, so it is the whole message.
    #[error(transparent)]
    Template(#[from] TemplateError),

    /// An expression inserts a value that is no text and no number, whose JSON rendering would make a
    /// URI the source never named.
    #[error("The URI template `{template}` inserts {shape}, which is no text")]
    NotText {
        /// The expression, or the whole template, that gave the value.
        template: TemplateSource,
        /// What it gave instead of text.
        shape: NonTextShape,
    },

    /// The filter of a section refuses the text the section joined.
    #[error("The `{filter}` section of a URI template cannot read the text it joined")]
    SectionRefused {
        /// The section's filter.
        filter: DirectFilter,
        /// Why it refused the text.
        #[source]
        refusal: ValueRefusal,
    },

    /// The rendered text is not the URI it has to be.
    #[error(transparent)]
    Invalid(#[from] InvalidUri),
}
