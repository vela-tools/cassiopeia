//! The qualifiers of a lowered v4 document in mapping format v5: `datasetId`, `observedAt`,
//! `expiresAt` and `unitCode`.

use crate::migration::entity_migration::EntityMigration;
use cassiopeia_mapping::{
    conversion::{property_conversion::PropertyConversion, value_reading::ValueReading},
    document::{
        dataset_id_declaration::DatasetIdDeclaration,
        qualifiers::{QualifierDeclaration, Qualifiers},
        structured_value::StructuredValue,
        template_form::Written,
        value_declaration::ValueDeclaration,
    },
    refusal::declaration_path::DeclarationPath,
    template::{
        TemplateSource,
        source_rewrite::{is_one_expression, with_safe_expressions},
        template_namespaces::TemplateNamespaces,
        template_shape::TemplateShape,
        uri::uri_template::UriTemplate,
    },
};
use cassiopeia_ngsi_ld::entity::dataset_reference::DatasetReference;
use serde_json::Value as JsonValue;

/// Why a qualifier read as something other than text or a time changes.
const READING_CAUSE: &str = "v5 reads a qualifier as text, judged where it is written, where v4 read it as its `transformation` names";

/// Why a qualifier of another shape is left out.
const SHAPE_CAUSE: &str = "the qualifier is not built from a template, which is all v5 reads one from";

/// Why a literal `datasetId` that is no URI is left out.
const DATASET_ID_LITERAL_CAUSE: &str = "the literal `datasetId` is no URI, which v4 refuses for every record and v5 when the mapping loads";

/// Why a `datasetId` that is no URI template is left out.
const DATASET_ID_TEMPLATE_CAUSE: &str =
    "the `datasetId` template holds literal text that is no URI text, which v4 refuses for every record and v5 when the mapping loads";

/// How a qualifier is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QualifierKind {
    /// `observedAt` or `expiresAt`, which v5 reads as a time.
    Time,
    /// `unitCode` or `datasetId`, which v5 reads as text.
    Text,
}

impl EntityMigration<'_> {
    /// The `datasetId`, `observedAt` and `expiresAt` of the declaration at `path`.
    pub(crate) fn qualifiers(&mut self, path: &DeclarationPath, qualifiers: &Qualifiers<Written>) -> Qualifiers<Written> {
        let dataset_id = qualifiers
            .dataset_id()
            .as_ref()
            .and_then(|dataset_id| self.dataset_id(&path.key("datasetId"), dataset_id));
        let observed_at = qualifiers
            .observed_at()
            .as_ref()
            .and_then(|observed_at| self.qualifier(&path.key("observedAt"), observed_at, QualifierKind::Time));
        let expires_at = qualifiers
            .expires_at()
            .as_ref()
            .and_then(|expires_at| self.qualifier(&path.key("expiresAt"), expires_at, QualifierKind::Time));
        Qualifiers::new(dataset_id, observed_at, expires_at)
    }

    /// The `unitCode` at `path`.
    pub(crate) fn unit_code(&mut self, path: &DeclarationPath, unit_code: &QualifierDeclaration<Written>) -> Option<QualifierDeclaration<Written>> {
        self.qualifier(path, unit_code, QualifierKind::Text)
    }

    /// The qualifier at `path`: its template read as text. A time reading of a time qualifier is
    /// implied, and any other reading is listed as changed.
    fn qualifier(&mut self, path: &DeclarationPath, qualifier: &QualifierDeclaration<Written>, kind: QualifierKind) -> Option<QualifierDeclaration<Written>> {
        let implied = match (qualifier.reading(), kind) {
            (PropertyConversion::One(ValueReading::Text), QualifierKind::Time | QualifierKind::Text)
            | (PropertyConversion::One(ValueReading::Temporal(_)), QualifierKind::Time) => true,
            (PropertyConversion::One(_) | PropertyConversion::Array, QualifierKind::Time | QualifierKind::Text) => false,
        };
        if !implied {
            self.log.changed(path, READING_CAUSE.to_owned());
        }
        let template = self.qualifier_template(path, qualifier.value())?;
        Some(QualifierDeclaration::new(
            ValueDeclaration::Structured(StructuredValue::Template(template)),
            PropertyConversion::One(ValueReading::Text),
        ))
    }

    /// The template a qualifier at `path` reads its value from: its template, the parts of a list
    /// joined, or a literal's JSON text.
    fn qualifier_template(&mut self, path: &DeclarationPath, value: &ValueDeclaration<Written>) -> Option<TemplateSource> {
        match value {
            ValueDeclaration::Structured(StructuredValue::Template(template)) => Some(self.templates.template(template)),
            ValueDeclaration::Parts(parts) if !parts.is_empty() => {
                let templates = parts.iter().map(|part| self.part_template(part)).collect::<Vec<TemplateSource>>();
                Some(self.joined_text(path, &templates))
            }
            ValueDeclaration::Structured(StructuredValue::Literal(literal @ (JsonValue::Bool(_) | JsonValue::Number(_)))) => {
                Some(TemplateSource::new(literal.to_string()))
            }
            ValueDeclaration::Parts(_)
            | ValueDeclaration::Members(_)
            | ValueDeclaration::Structured(
                StructuredValue::Literal(JsonValue::Null | JsonValue::String(_) | JsonValue::Array(_) | JsonValue::Object(_))
                | StructuredValue::Object(_)
                | StructuredValue::Array(_),
            ) => {
                self.log.changed(path, SHAPE_CAUSE.to_owned());
                None
            }
        }
    }

    /// The `datasetId` at `path`: `@none` as the default instance, a literal URI, a lone expression
    /// whose value is the URI, and any other template inserting each value raw, as v4 parses the
    /// text it renders as a URI.
    fn dataset_id(&mut self, path: &DeclarationPath, dataset_id: &DatasetIdDeclaration<Written>) -> Option<DatasetIdDeclaration<Written>> {
        let qualifier = match dataset_id {
            DatasetIdDeclaration::V4(qualifier) => qualifier,
            // The migrated document owns its declarations, apart from the lowered one.
            DatasetIdDeclaration::Uri(_) | DatasetIdDeclaration::DefaultInstance | DatasetIdDeclaration::Each { .. } => return Some(dataset_id.clone()),
        };
        if qualifier.reading() != PropertyConversion::One(ValueReading::Text) {
            self.log.changed(path, READING_CAUSE.to_owned());
        }
        let template = self.qualifier_template(path, qualifier.value())?;
        if let TemplateShape::Literal(literal) = TemplateShape::of(&template, TemplateNamespaces::Entities) {
            if literal == DatasetReference::DEFAULT_INSTANCE {
                return Some(DatasetIdDeclaration::DefaultInstance);
            }
            let Ok(uri) = UriTemplate::classify(&template, TemplateNamespaces::Entities) else {
                self.log.changed(path, DATASET_ID_LITERAL_CAUSE.to_owned());
                return None;
            };
            return Some(DatasetIdDeclaration::Uri(uri));
        }
        let raw = if is_one_expression(&template) {
            template
        } else {
            with_safe_expressions(&template)
        };
        let Ok(uri) = UriTemplate::classify(&raw, TemplateNamespaces::Entities) else {
            self.log.changed(path, DATASET_ID_TEMPLATE_CAUSE.to_owned());
            return None;
        };
        Some(DatasetIdDeclaration::Uri(uri))
    }
}
