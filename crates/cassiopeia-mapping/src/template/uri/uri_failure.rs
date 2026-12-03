use crate::{
    reading::value_refusal::ValueRefusal,
    template::{TemplateSource, error::TemplateError, filter::direct_filter::DirectFilter, template_origin::TemplateOrigin},
};
use cassiopeia_ngsi_ld::entity::invalid_uri::InvalidUri;
use cassiopeia_uri_template::non_text_shape::NonTextShape;
use thiserror::Error;

/// Why a URI template gives no URI for one record, beyond resolving to nothing.
#[derive(Debug, Error)]
pub enum UriFailure {
    /// A template the URI template is made of fails to render, or a section's filter cannot decode
    /// the text the section joined. The template's own error names its declaration and mapping
    /// document, so it is the whole message.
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
    ///
    /// The section is a template of its own, so where the refusal costs what a template's failure
    /// costs it is reported as the failure of the section's template (see
    /// [`TemplateOrigin::unreadable`]).
    #[error("The `{filter}` section of a URI template cannot read the text it joined")]
    SectionRefused {
        /// The section's filter.
        filter: DirectFilter,
        /// The section as the mapping document wrote it, and where it is declared, boxed so this
        /// variant does not enlarge every `Result` carrying the failure past the large-error
        /// threshold.
        origin: Box<TemplateOrigin>,
        /// Why it refused the text.
        #[source]
        refusal: ValueRefusal,
    },

    /// The rendered text is not the URI it has to be.
    #[error(transparent)]
    Invalid(#[from] InvalidUri),
}
