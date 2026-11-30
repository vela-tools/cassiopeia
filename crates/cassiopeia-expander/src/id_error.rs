use cassiopeia_mapping::{
    document::entity_label::EntityLabel,
    template::{error::TemplateError, template_namespaces::TemplateNamespaces, uri::uri_failure::UriFailure},
};
use cassiopeia_ngsi_ld::entity::entity_types::EntityTypes;
use thiserror::Error;

/// Why an entity's identifier, or a relationship's object, gives no identifier the pipeline can
/// carry.
#[derive(Debug, Error)]
pub enum IdError {
    /// The identifier renders nothing, so no entity is named.
    #[error("{}", absent_message(entity_type, label, *namespaces))]
    Absent {
        /// The entity type the identifier was meant to name.
        entity_type: EntityTypes,
        /// The label of the entity template whose identifier rendered nothing, which a mapping
        /// format v5 failure is told apart by.
        label: EntityLabel,
        /// The namespaces the identifier's template reads, which say how the identifier is made: a
        /// mapping format v4 identity mints a URN, a mapping format v5 `id` names the URI itself.
        namespaces: TemplateNamespaces,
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

/// What an identifier that renders nothing costs, said the way the format the template reading
/// `namespaces` is written in makes identifiers: a mapping format v4 failure names the entity type,
/// and a mapping format v5 one the entity template, so the failures of two templates of one type
/// are reported apart.
fn absent_message(entity_type: &EntityTypes, label: &EntityLabel, namespaces: TemplateNamespaces) -> String {
    match namespaces {
        TemplateNamespaces::V4 => format!("The identifier resolved for a '{entity_type}' entity is empty, so no URN can be minted"),
        TemplateNamespaces::Entities => format!("The `id` of the entity template '{label}' resolved to nothing, so it names no '{entity_type}' entity"),
    }
}

impl IdError {
    /// The error `failure` is for an identifier rendered from a template reading `namespaces`.
    ///
    /// A template's own failure is told apart from every other: it names the declaration that
    /// failed. A section whose reading filter refuses its text is a template of its own, so its
    /// refusal is the failure of that template, which a run counts under the reader's code. Under
    /// the namespaces of mapping format v4, which mints its identifiers, every other failure is an
    /// identity that cannot be minted.
    #[must_use]
    pub fn rendering(failure: UriFailure, namespaces: TemplateNamespaces) -> IdError {
        match (failure, namespaces) {
            (UriFailure::Template(error), TemplateNamespaces::V4 | TemplateNamespaces::Entities) => IdError::Template(error),
            (UriFailure::SectionRefused { origin, refusal, .. }, TemplateNamespaces::V4 | TemplateNamespaces::Entities) => {
                IdError::Template(origin.unreadable(refusal))
            }
            (other @ (UriFailure::NotText { .. } | UriFailure::Invalid(_)), TemplateNamespaces::V4) => IdError::Unminted(other),
            (other @ (UriFailure::NotText { .. } | UriFailure::Invalid(_)), TemplateNamespaces::Entities) => IdError::Uri(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::id_error::IdError;
    use cassiopeia_mapping::{
        document::entity_label::EntityLabel,
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::{
            TemplateSource,
            error::ResolutionFailure,
            filter::direct_filter::DirectFilter,
            template_namespaces::TemplateNamespaces,
            template_origin::TemplateOrigin,
            uri::uri_failure::UriFailure,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::entity::{entity_types::EntityTypes, invalid_uri::InvalidUri, name::NameBuf};
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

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

    #[test]
    fn a_section_refusing_its_text_is_the_failure_of_the_section_s_template_in_either_format() {
        let section = "{% filter as_integer %}{{ n | safe }}{% endfilter %}";
        for namespaces in [TemplateNamespaces::V4, TemplateNamespaces::Entities] {
            let refused = UriFailure::SectionRefused {
                filter: DirectFilter::AsInteger,
                origin: Box::new(TemplateOrigin::new(
                    TemplateSource::new(section),
                    TemplateLocation::new(Arc::from(Path::new("m.json5")), TemplateSite::Id),
                )),
                refusal: ValueRefusal::unusable(RequiredValue::Integer, "abc"),
            };

            let error = IdError::rendering(refused, namespaces);

            assert!(
                matches!(&error, IdError::Template(failed) if matches!(failed.failure.as_ref(), ResolutionFailure::Unreadable { template, .. } if template.as_str() == section)),
                "{error:?}"
            );
        }
    }

    #[test]
    fn an_absent_identifier_is_said_the_way_its_format_makes_identifiers() {
        let entity_type = EntityTypes::from(NameBuf::new("Station").unwrap());
        let absent = |namespaces| IdError::Absent {
            entity_type: entity_type.clone(),
            label: EntityLabel::new("station").unwrap(),
            namespaces,
        };

        assert_eq!(
            absent(TemplateNamespaces::V4).to_string(),
            "The identifier resolved for a 'Station' entity is empty, so no URN can be minted"
        );
        assert_eq!(
            absent(TemplateNamespaces::Entities).to_string(),
            "The `id` of the entity template 'station' resolved to nothing, so it names no 'Station' entity"
        );
    }
}
