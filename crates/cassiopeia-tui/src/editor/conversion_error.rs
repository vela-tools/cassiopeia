use crate::editor::editor_reading::EditorReading;
use cassiopeia_mapping::{
    document::member_name::MemberName,
    error::MappingError,
    refusal::refusal_reason::RefusalReason,
    template::uri::uri_template_error::UriTemplateError,
};
use cassiopeia_mapping_v5::print_error::PrintError;
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, error::NgsiLdError, name::NameBuf};
use thiserror::Error;

/// Why the wizard's editing tree cannot become a mapping format v5 document.
///
/// The editing tree carries free text the user typed: names, a target model, an entity id and
/// source templates. It is validated here, where it becomes the mapping model, and the printed text
/// is then read back by the loader, whose refusal is reported as it is.
#[derive(Debug, Error)]
pub enum ConversionError {
    /// An attribute name in the editing tree is not a valid NGSI-LD attribute name.
    #[error("'{name}' is not a valid attribute name")]
    AttributeName {
        /// The name as the user typed it.
        name: String,
        /// Why the name is not a valid NGSI-LD attribute name.
        source: NgsiLdError,
    },

    /// A relationship's target model is not a valid NGSI-LD model identifier.
    #[error("'{entity}' is not a valid target model")]
    TargetEntity {
        /// The target model as the user typed it.
        entity: String,
        /// Why the target model is not a valid identifier.
        source: NgsiLdError,
    },

    /// The entity `id` cannot be read as the `id` of an entity template.
    #[error("the entity id {0}")]
    EntityId(#[source] RefusalReason),

    /// A relationship's object, built from one of its source templates, can never render a URI.
    #[error("an object of `{attribute}` can never render a URI")]
    Object {
        /// The relationship.
        attribute: NameBuf,
        /// Why the object can never render a URI.
        source: UriTemplateError,
    },

    /// A `vocab` value of a `VocabProperty` with no template syntax is not the vocab value its
    /// reading admits.
    #[error("a `vocab` value of `{attribute}` {reason}")]
    VocabLiteral {
        /// The `VocabProperty`.
        attribute: NameBuf,
        /// Why reading the value refuses it, as the loader words it.
        #[source]
        reason: RefusalReason,
    },

    /// A `vocab` value of a `VocabProperty` with template syntax can never render a URI.
    #[error("a `vocab` value of `{attribute}` can never render a URI")]
    VocabTemplate {
        /// The `VocabProperty`.
        attribute: NameBuf,
        /// Why the value can never render a URI.
        source: UriTemplateError,
    },

    /// A `GeoProperty` has a number of source templates that is no point's coordinates.
    #[error("`{attribute}` has {parts} source templates, but a Point has 2 or 3 coordinates; give one template for the whole geometry")]
    PointCoordinates {
        /// The `GeoProperty`.
        attribute: NameBuf,
        /// How many source templates it has.
        parts: usize,
    },

    /// A `LanguageProperty` has several source templates, where its `languageMap` is read from one.
    #[error("`{attribute}` has several source templates, but its `languageMap` is read from one")]
    LanguageParts {
        /// The `LanguageProperty`.
        attribute: NameBuf,
    },

    /// An attribute of a type written from templates is assembled from members.
    #[error("`{attribute}` is a {kind}, which is written from source templates, not assembled from members")]
    AssembledKind {
        /// The attribute.
        attribute: NameBuf,
        /// Its type.
        kind: NgsiLdAttributeKind,
    },

    /// A member of an object has a reading that no `as_*` filter can apply to its source template,
    /// since the template is not one expression, or since the reading is a time.
    #[error("the member `{member}` cannot be read as {reading}: only a source template that is one `{{{{ }}}}` expression takes an `as_*` filter")]
    MemberReading {
        /// The member.
        member: MemberName,
        /// Its reading.
        reading: EditorReading,
    },

    /// The mapping model cannot be printed as mapping format v5 text.
    #[error(transparent)]
    Print(#[from] PrintError),

    /// The printed text does not load.
    #[error(transparent)]
    Mapping(#[from] MappingError),

    /// The printed text loads as a mapping other than the one printed.
    #[error("the printed mapping reads back as another mapping")]
    ReadBackDiffers,

    /// No data model is chosen.
    #[error("no data model is chosen")]
    NoModel,
}

#[cfg(test)]
mod tests {
    use crate::editor::{conversion_error::ConversionError, editor_reading::EditorReading};
    use cassiopeia_mapping::{conversion::reading_name::ReadingName, document::member_name::MemberName};
    use cassiopeia_ngsi_ld::entity::name::NameBuf;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_point_refusal_names_the_attribute_and_its_count() {
        let refusal = ConversionError::PointCoordinates {
            attribute: NameBuf::new("location").unwrap(),
            parts: 4,
        };

        assert_eq!(
            refusal.to_string(),
            "`location` has 4 source templates, but a Point has 2 or 3 coordinates; give one template for the whole geometry"
        );
    }

    #[test]
    fn a_member_reading_refusal_names_the_member_and_the_filter_rule() {
        let refusal = ConversionError::MemberReading {
            member: MemberName::from("postalCode".to_owned()),
            reading: EditorReading::Named(ReadingName::Integer),
        };

        assert_eq!(
            refusal.to_string(),
            "the member `postalCode` cannot be read as integer: only a source template that is one `{{ }}` expression takes an `as_*` filter"
        );
    }
}
