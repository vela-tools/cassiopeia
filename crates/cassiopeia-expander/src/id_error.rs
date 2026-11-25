use cassiopeia_mapping::template::{error::TemplateError, uri::uri_failure::UriFailure};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use thiserror::Error;

/// Why an entity's identifier, or a relationship's object, gives no identifier the pipeline can
/// carry.
#[derive(Debug, Error)]
pub enum IdError {
    /// The identifier renders nothing, so no entity is named.
    #[error("The identifier resolved for a '{entity_type}' entity is empty, so no URN can be minted")]
    Absent {
        /// The entity type the identifier was meant to name.
        entity_type: NameBuf,
    },

    /// A template the identifier is rendered from failed to resolve against the source record. The
    /// template's own error names its declaration and mapping document, so it is the whole message.
    #[error(transparent)]
    Template(TemplateError),

    /// The rendered identifier is not the URI it has to be, or a value inserted into it is no text.
    #[error(transparent)]
    Uri(UriFailure),

    /// The rendered identifier is an absolute URI but no URN, which no entity Cassiopeia writes is
    /// identified by yet.
    #[error("`{uri}` is no URN, so it cannot identify an entity")]
    NotUrn {
        /// The rendered URI, kept as-is because it is unvalidated input.
        uri: Box<str>,
    },
}

impl From<UriFailure> for IdError {
    // Manual because a template's failure is told apart from every other failure of the URI it
    // renders, which no derive splits.
    fn from(failure: UriFailure) -> IdError {
        match failure {
            UriFailure::Template(error) => IdError::Template(error),
            other @ (UriFailure::NotText { .. } | UriFailure::SectionRefused { .. } | UriFailure::Invalid(_)) => IdError::Uri(other),
        }
    }
}
