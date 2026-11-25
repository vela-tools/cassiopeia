use cassiopeia_mapping::template::{error::TemplateError, template_namespaces::TemplateNamespaces, uri::uri_failure::UriFailure};
use cassiopeia_ngsi_ld::entity::entity_types::EntityTypes;
use thiserror::Error;

/// Why an entity's identifier, or a relationship's object, gives no identifier the pipeline can
/// carry.
#[derive(Debug, Error)]
pub enum IdError {
    /// The identifier renders nothing, so no entity is named.
    #[error("The identifier resolved for a '{entity_type}' entity is empty, so no URN can be minted")]
    Absent {
        /// The entity type the identifier was meant to name.
        entity_type: EntityTypes,
    },

    /// A template the identifier is rendered from failed to resolve against the source record. The
    /// template's own error names its declaration and mapping document, so it is the whole message.
    #[error(transparent)]
    Template(TemplateError),

    /// The rendered identifier is not the URI it has to be, a value inserted into it is no text, or
    /// a section's filter refused its text.
    #[error(transparent)]
    Uri(UriFailure),

    /// The identifier a mapping format v4 identity, or relationship target, mints is not the URN it
    /// has to be, as under an entity type such as `Straße`, so no entity can be minted from it.
    ///
    /// Exists for mapping format v4 only, and is removed with it.
    #[error(transparent)]
    Unminted(UriFailure),
}

impl IdError {
    /// The error `failure` is for an identifier rendered from a template reading `namespaces`.
    ///
    /// A template's own failure is told apart from every other: it names the declaration that
    /// failed. Under the namespaces of mapping format v4, which mints its identifiers, every other
    /// failure is an identity that cannot be minted.
    #[must_use]
    pub fn rendering(failure: UriFailure, namespaces: TemplateNamespaces) -> IdError {
        match (failure, namespaces) {
            (UriFailure::Template(error), TemplateNamespaces::V4 | TemplateNamespaces::Entities) => IdError::Template(error),
            (other @ (UriFailure::NotText { .. } | UriFailure::SectionRefused { .. } | UriFailure::Invalid(_)), TemplateNamespaces::V4) => {
                IdError::Unminted(other)
            }
            (other @ (UriFailure::NotText { .. } | UriFailure::SectionRefused { .. } | UriFailure::Invalid(_)), TemplateNamespaces::Entities) => {
                IdError::Uri(other)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::id_error::IdError;
    use cassiopeia_mapping::template::{template_namespaces::TemplateNamespaces, uri::uri_failure::UriFailure};
    use cassiopeia_ngsi_ld::entity::invalid_uri::InvalidUri;

    fn invalid() -> UriFailure {
        UriFailure::Invalid(InvalidUri::NotAbsolute { text: Box::from("B 12") })
    }

    #[test]
    fn an_identifier_that_is_no_uri_is_unminted_under_v4_and_no_uri_under_v5_keeping_its_message() {
        let v4 = IdError::rendering(invalid(), TemplateNamespaces::V4);
        let v5 = IdError::rendering(invalid(), TemplateNamespaces::Entities);

        assert!(matches!(v4, IdError::Unminted(UriFailure::Invalid(_))), "{v4:?}");
        assert!(matches!(v5, IdError::Uri(UriFailure::Invalid(_))), "{v5:?}");
        assert_eq!(v4.to_string(), v5.to_string());
    }
}
