use crate::context_field::{ContextField, ContextFieldKind};

/// Whether a context field takes part in a diagnostic's identity.
///
/// The split is what keeps the terminal quiet. A hundred entities rejected for one reason must
/// collapse into one line with a count, which they can only do if the entity ids they differ by stay
/// out of the key. Anything that names *why* something failed is defining; anything that names
/// *which occurrence* is incidental. A source file is defining: a diagnostic that names one is about
/// that file, such as the rows skipped from it, so two files' diagnostics are two findings, and
/// folding the second into the first would hide what it says about its own file. A mapping document
/// is defining for the same reason.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FieldRole {
    /// The field distinguishes one failure from another, so it belongs to the identity.
    Defining,
    /// The field describes one occurrence, so it is carried alongside the identity.
    Incidental,
}

impl ContextField {
    /// Whether this field defines the failure or merely describes one occurrence of it.
    #[must_use]
    pub fn role(&self) -> FieldRole {
        match self.kind() {
            ContextFieldKind::HttpStatus
            | ContextFieldKind::Endpoint
            | ContextFieldKind::ProblemType
            | ContextFieldKind::EntityType
            | ContextFieldKind::EntityTemplate
            | ContextFieldKind::Schema
            | ContextFieldKind::Attribute
            | ContextFieldKind::InstancePath
            | ContextFieldKind::SchemaPath
            | ContextFieldKind::Keyword
            | ContextFieldKind::Detail
            | ContextFieldKind::RenamedColumn
            | ContextFieldKind::UnitText
            | ContextFieldKind::Source
            | ContextFieldKind::Collection
            | ContextFieldKind::MappingDocument => FieldRole::Defining,
            ContextFieldKind::Entities
            | ContextFieldKind::Attempt
            | ContextFieldKind::PayloadBytes
            | ContextFieldKind::BodyEcho
            | ContextFieldKind::RegistrationId
            | ContextFieldKind::BatchSize => FieldRole::Incidental,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        context_field::{ContextField, ContextFieldKind},
        detail::Detail,
        entity_template_name::EntityTemplateName,
        field_role::FieldRole,
        json_pointer::JsonPointer,
        schema_keyword::SchemaKeyword,
        schema_label::SchemaLabel,
        unit_text::UnitText,
    };
    use cassiopeia_common::{captured_body::CapturedBody, collection::CollectionName, input::Input, masked_url::MaskedUrl};
    use cassiopeia_csv_column::{column_key::ColumnKey, column_number::ColumnNumber, renamed_column::RenamedColumn};
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
    use http::StatusCode;
    use iri_rs::IriBuf;
    use pretty_assertions::assert_eq;
    use std::{collections::HashSet, path::PathBuf};
    use strum::IntoEnumIterator;
    use url::Url;

    /// One field of every kind, so a role assertion can be made over the whole vocabulary.
    fn every_field() -> Vec<ContextField> {
        vec![
            ContextField::HttpStatus(StatusCode::BAD_REQUEST),
            ContextField::Endpoint(MaskedUrl::plain(Url::parse("https://broker/ngsi-ld/v1/entityOperations/upsert").unwrap())),
            ContextField::ProblemType("about:blank".parse().unwrap()),
            ContextField::EntityType(NameBuf::new("AirQualityObserved").unwrap().into()),
            ContextField::EntityTemplate(EntityTemplateName::new("flight")),
            ContextField::Schema(SchemaLabel::new("dataModel.Environment/AirQualityObserved")),
            ContextField::Attribute(AttributePath::top_level(NameBuf::new("dateObserved").unwrap())),
            ContextField::InstancePath(JsonPointer::new("/dateObserved")),
            ContextField::SchemaPath(JsonPointer::new("/properties/dateObserved/format")),
            ContextField::Keyword(SchemaKeyword::Format),
            ContextField::Detail(Detail::new("not a valid DateTime")),
            ContextField::RenamedColumn(RenamedColumn {
                wanted: ColumnKey::from("value".to_owned()),
                holder: ColumnNumber::of_index(1),
                column: ColumnNumber::of_index(2),
                key: ColumnKey::from("value@3".to_owned()),
            }),
            ContextField::UnitText(UnitText::new("ug/m3")),
            ContextField::Entities {
                first: IriBuf::new("urn:ngsi-ld:A:1".to_owned()).unwrap(),
                additional: 99,
            },
            ContextField::Source(Input::Local(PathBuf::from("/data/air.csv"))),
            ContextField::Collection(CollectionName::from("Camera")),
            ContextField::MappingDocument(PathBuf::from("/maps/air.json5")),
            ContextField::Attempt { attempt: 2, limit: 3 },
            ContextField::PayloadBytes(4096),
            ContextField::BodyEcho(CapturedBody::capped(b"<html>".to_vec(), 2048)),
            ContextField::RegistrationId(IriBuf::new("urn:ngsi-ld:ContextSourceRegistration:1".to_owned()).unwrap()),
            ContextField::BatchSize(100),
        ]
    }

    #[test]
    fn the_sample_covers_every_field_kind() {
        let covered: HashSet<ContextFieldKind> = every_field().iter().map(ContextField::kind).collect();

        assert_eq!(covered, ContextFieldKind::iter().collect::<HashSet<_>>());
    }

    #[test]
    fn exactly_the_occurrence_describing_fields_are_incidental() {
        let incidental: HashSet<ContextFieldKind> = every_field()
            .iter()
            .filter(|field| field.role() == FieldRole::Incidental)
            .map(ContextField::kind)
            .collect();

        assert_eq!(
            incidental,
            HashSet::from([
                ContextFieldKind::Entities,
                ContextFieldKind::Attempt,
                ContextFieldKind::PayloadBytes,
                ContextFieldKind::BodyEcho,
                ContextFieldKind::RegistrationId,
                ContextFieldKind::BatchSize,
            ])
        );
    }

    #[test]
    fn every_other_field_is_defining() {
        let defining = every_field().iter().filter(|field| field.role() == FieldRole::Defining).count();

        assert_eq!(defining, every_field().len() - 6);
    }
}
