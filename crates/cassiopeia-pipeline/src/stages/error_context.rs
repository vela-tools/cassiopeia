use cassiopeia_diagnostic::{context_field::ContextField, entity_template_name::EntityTemplateName};
use cassiopeia_expander::{error::ExpanderError, id_error::IdError, scope_error::ScopeError};
use cassiopeia_extractor::error::ExtractionError;
use cassiopeia_mapping::{
    template::{error::TemplateError, template_namespaces::TemplateNamespaces},
    template_location::TemplateLocation,
};
use cassiopeia_transformer::error::TransformationError;

/// A stage failure that names the fact, besides its code, that tells it from another failure of the
/// same code.
///
/// One capability, declared here for the same reason as [`CodedError`](crate::stages::coded_error::CodedError):
/// the error types belong to their own crates and the context vocabulary to the diagnostic crate.
/// The reporter collapses diagnostics that agree on severity, code, defining context and causes, so
/// a failure whose headline alone names what it is about, such as the collection a record belongs
/// to or the entity template of a mapping format v5 document that declares what failed, would be
/// folded into the first of its code and never named. Every implementation matches exhaustively, so
/// a new variant is a compile error until it says whether it needs such a fact.
///
/// The fact is read from a failure that is kept: the failures a batch skips are grouped by it, as
/// the reporter collapses them, before the first of each group is reported, so the fact is copied
/// out of the failure.
pub(crate) trait ErrorContext {
    /// The defining fact this failure carries, if it carries one.
    fn defining_context(&self) -> Option<ContextField>;
}

impl ErrorContext for ExpanderError {
    fn defining_context(&self) -> Option<ContextField> {
        match self {
            // The field owns its name past the failure it is read from.
            ExpanderError::UnmatchedCollection(collection) => Some(ContextField::Collection(collection.clone())),
            ExpanderError::Id(error) => error.defining_context(),
            ExpanderError::Scope(error) => error.defining_context(),
            ExpanderError::Expiry(error) | ExpanderError::Each(error) => template_field(error),
            // The record carries no collection, so there is none to name.
            ExpanderError::CollectionMissing => None,
        }
    }
}

impl ErrorContext for IdError {
    fn defining_context(&self) -> Option<ContextField> {
        match self {
            IdError::Absent { label, namespaces, .. } => match namespaces {
                TemplateNamespaces::Entities => Some(ContextField::EntityTemplate(EntityTemplateName::from(label))),
                // A mapping format v4 failure names the entity type, and its one entity template has
                // no label to tell it from another.
                TemplateNamespaces::V4 => None,
            },
            IdError::Template(error) => template_field(error),
            IdError::Uri { location, .. } => entity_field(location),
            // A mapping format v4 identity that cannot be minted names the entity type, and its one
            // entity template has no label to tell it from another.
            IdError::Unminted(_) => None,
        }
    }
}

impl ErrorContext for ScopeError {
    fn defining_context(&self) -> Option<ContextField> {
        match self {
            ScopeError::Template(error) => template_field(error),
            ScopeError::Invalid { origin, .. }
            | ScopeError::FieldNotText { origin, .. }
            | ScopeError::ValueNotText { origin, .. }
            | ScopeError::ItemNotText { origin, .. } => entity_field(&origin.location),
        }
    }
}

impl ErrorContext for ExtractionError {
    fn defining_context(&self) -> Option<ContextField> {
        match self {
            ExtractionError::RecursionLimitExceeded { .. } => None,
        }
    }
}

impl ErrorContext for TransformationError {
    fn defining_context(&self) -> Option<ContextField> {
        match self {
            TransformationError::Build { .. } => None,
        }
    }
}

/// The entity template of a mapping format v5 document that declares the failed template, or `None`
/// for a template of a mapping format v4 document, whose one entity template has no label.
fn template_field(error: &TemplateError) -> Option<ContextField> {
    entity_field(&error.location)
}

/// The entity template of a mapping format v5 document that declares the template at `location`,
/// or `None` for a template of a mapping format v4 document, whose one entity template has no label.
fn entity_field(location: &TemplateLocation) -> Option<ContextField> {
    location
        .root
        .entity
        .as_deref()
        .map(|label| ContextField::EntityTemplate(EntityTemplateName::from(label)))
}

#[cfg(test)]
mod tests {
    use crate::stages::error_context::ErrorContext;
    use cassiopeia_common::collection::CollectionName;
    use cassiopeia_diagnostic::{context_field::ContextField, entity_template_name::EntityTemplateName};
    use cassiopeia_expander::{error::ExpanderError, id_error::IdError, scope_error::ScopeError};
    use cassiopeia_mapping::{
        document::entity_label::EntityLabel,
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::{
            TemplateSource,
            error::{ResolutionFailure, TemplateError},
            field_path::FieldPath,
            field_reference::FieldReference,
            template_namespaces::TemplateNamespaces,
            template_origin::TemplateOrigin,
            uri::uri_failure::UriFailure,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::entity::{entity_types::EntityTypes, error::NgsiLdError, invalid_uri::InvalidUri, name::NameBuf};
    use cassiopeia_uri_template::non_text_shape::NonTextShape;
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    fn models() -> ContextField {
        ContextField::EntityTemplate(EntityTemplateName::new("models"))
    }

    fn label() -> EntityLabel {
        EntityLabel::new("models").unwrap()
    }

    /// A failure of an identifier template, declared by `entity` in a mapping format v5 document or,
    /// without one, by the one entity template of a mapping format v4 document.
    fn failed_template(entity: Option<Arc<EntityLabel>>) -> TemplateError {
        TemplateError {
            location: declared_at(TemplateSite::Id, entity),
            failure: Box::new(ResolutionFailure::Unreadable {
                template: TemplateSource::new("{{ n | as_integer }}"),
                refusal: ValueRefusal::unusable(RequiredValue::Integer, "abc"),
            }),
        }
    }

    fn absent(namespaces: TemplateNamespaces) -> IdError {
        IdError::Absent {
            entity_type: EntityTypes::from(NameBuf::new("Model").unwrap()),
            label: label(),
            namespaces,
        }
    }

    #[test]
    fn an_unmatched_collection_names_the_collection() {
        let error = ExpanderError::UnmatchedCollection(CollectionName::from("Camera"));

        assert_eq!(error.defining_context(), Some(ContextField::Collection(CollectionName::from("Camera"))));
    }

    #[test]
    fn a_record_without_a_collection_names_none() {
        assert_eq!(ExpanderError::CollectionMissing.defining_context(), None);
    }

    #[test]
    fn an_absent_identifier_of_a_v5_entity_template_names_the_template() {
        assert_eq!(ExpanderError::Id(absent(TemplateNamespaces::Entities)).defining_context(), Some(models()));
    }

    #[test]
    fn an_absent_identifier_of_a_v4_entity_names_no_template() {
        assert_eq!(ExpanderError::Id(absent(TemplateNamespaces::V4)).defining_context(), None);
    }

    #[test]
    fn a_failed_template_names_the_v5_entity_template_that_declares_it() {
        let declared = || failed_template(Some(Arc::new(label())));

        assert_eq!(ExpanderError::Id(IdError::Template(declared())).defining_context(), Some(models()));
        assert_eq!(ExpanderError::Scope(ScopeError::Template(declared())).defining_context(), Some(models()));
        assert_eq!(ExpanderError::Expiry(declared()).defining_context(), Some(models()));
        assert_eq!(ExpanderError::Each(declared()).defining_context(), Some(models()));
    }

    #[test]
    fn a_failed_template_of_a_v4_document_names_no_template() {
        assert_eq!(ExpanderError::Id(IdError::Template(failed_template(None))).defining_context(), None);
        assert_eq!(ExpanderError::Expiry(failed_template(None)).defining_context(), None);
    }

    /// Where a template at `site` is declared: in the entity template `models` of a mapping format
    /// v5 document when `entity` says so, and in the one entity template of a mapping format v4
    /// document otherwise.
    fn declared_at(site: TemplateSite, entity: Option<Arc<EntityLabel>>) -> TemplateLocation {
        let document = Arc::from(Path::new("m.json5"));
        match entity {
            Some(entity) => TemplateLocation::in_entity(document, entity, site),
            None => TemplateLocation::new(document, site),
        }
    }

    /// Every failure of a scope template written as `{{ n }}` that names the template rather than
    /// failing to render, declared at `location`.
    fn scope_refusals(location: &TemplateLocation) -> [ScopeError; 4] {
        let origin = || Box::new(TemplateOrigin::new(TemplateSource::new("{{ n }}"), location.clone()));
        [
            ScopeError::Invalid {
                origin: origin(),
                rejected: Box::from("urn:ngsi-ld:null"),
                source: NgsiLdError::NullScope,
            },
            ScopeError::FieldNotText {
                origin: origin(),
                field: FieldReference::new(FieldPath::new("n", TemplateNamespaces::Entities), Vec::new()),
                shape: NonTextShape::Boolean,
            },
            ScopeError::ValueNotText {
                origin: origin(),
                shape: NonTextShape::Number,
            },
            ScopeError::ItemNotText {
                origin: origin(),
                position: 2,
                shape: NonTextShape::Object,
            },
        ]
    }

    #[test]
    fn a_scope_a_v5_entity_template_cannot_carry_names_the_template() {
        for error in scope_refusals(&declared_at(TemplateSite::Scope, Some(Arc::new(label())))) {
            assert_eq!(ExpanderError::Scope(error).defining_context(), Some(models()));
        }
    }

    #[test]
    fn a_scope_a_v4_entity_cannot_carry_names_no_template() {
        for error in scope_refusals(&declared_at(TemplateSite::Scope, None)) {
            assert_eq!(ExpanderError::Scope(error).defining_context(), None);
        }
    }

    #[test]
    fn an_identifier_of_a_v5_entity_template_that_is_no_uri_names_the_template() {
        let error = IdError::Uri {
            location: Box::new(declared_at(TemplateSite::Id, Some(Arc::new(label())))),
            failure: UriFailure::Invalid(InvalidUri::NotAbsolute { text: Box::from("B 12") }),
        };

        assert_eq!(ExpanderError::Id(error).defining_context(), Some(models()));
    }

    #[test]
    fn an_identity_of_a_v4_entity_that_cannot_be_minted_names_no_template() {
        let error = IdError::Unminted(UriFailure::Invalid(InvalidUri::NotAbsolute { text: Box::from("B 12") }));

        assert_eq!(ExpanderError::Id(error).defining_context(), None);
    }
}
