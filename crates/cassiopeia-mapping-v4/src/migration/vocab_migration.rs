//! The `vocab` of a lowered v4 document in mapping format v5: a literal read when the mapping is
//! migrated, and any other template a URI template inserting each value raw.

use crate::migration::{
    entity_migration::EntityMigration,
    value_migration::{NULL_SOURCE_CAUSE, PartsMerge},
};
use cassiopeia_mapping::{
    conversion::value_reading::IdentifierReading,
    document::{
        structured_value::StructuredValue,
        template_form::Written,
        value_declaration::ValueDeclaration,
        vocab_property_declaration::VocabPropertyValue,
        vocab_template::VocabTemplate,
    },
    reading::vocab_value::read_vocab_value,
    refusal::declaration_path::DeclarationPath,
    template::{
        TemplateSource,
        source_rewrite::{is_one_expression, with_safe_expressions},
        template_namespaces::TemplateNamespaces,
        template_shape::TemplateShape,
        uri::uri_template::UriTemplate,
    },
};
use serde_json::Value as JsonValue;
use vec1::vec1;

/// Why a literal `vocab` that is not its identifier is left out.
const VOCAB_LITERAL_CAUSE: &str =
    "the literal `vocab` is not the identifier its reading names, which v4 refuses for every record and v5 when the mapping loads";

/// Why a `vocab` that is no URI template is left out.
const VOCAB_TEMPLATE_CAUSE: &str =
    "the `vocab` template holds literal text that is no URI text, which v4 refuses for every record and v5 when the mapping loads";

/// Why a `vocab` of another shape is left out.
const VOCAB_SHAPE_CAUSE: &str = "the `vocab` is not built from a template, which is all v5 reads one from";

impl EntityMigration<'_> {
    /// The v5 `vocab` at `path` a v4 `vocab` read from `value` as `reading` converts to: a literal
    /// read now, and any other template a URI template inserting each value raw, as v4 reads the
    /// text it renders.
    pub(crate) fn vocab_value(
        &mut self,
        path: &DeclarationPath,
        value: &ValueDeclaration<Written>,
        reading: IdentifierReading,
    ) -> Option<VocabPropertyValue<Written>> {
        let template = match value {
            ValueDeclaration::Structured(StructuredValue::Template(template)) => self.templates.template(template),
            ValueDeclaration::Parts(parts) => match self.parts(path, parts, PartsMerge::Joined)? {
                StructuredValue::Template(template) => template,
                StructuredValue::Literal(_) | StructuredValue::Object(_) | StructuredValue::Array(_) => return None,
            },
            ValueDeclaration::Structured(StructuredValue::Literal(JsonValue::Null)) => {
                self.log.dropped(path, NULL_SOURCE_CAUSE.to_owned());
                return None;
            }
            ValueDeclaration::Structured(StructuredValue::Literal(literal)) => TemplateSource::new(literal.to_string()),
            ValueDeclaration::Members(_) | ValueDeclaration::Structured(StructuredValue::Object(_) | StructuredValue::Array(_)) => {
                self.log.changed(path, VOCAB_SHAPE_CAUSE.to_owned());
                return None;
            }
        };
        let term = if let TemplateShape::Literal(literal) = TemplateShape::of(&template, TemplateNamespaces::Entities) {
            let Ok(term) = read_vocab_value(literal, Some(reading)) else {
                self.log.changed(path, VOCAB_LITERAL_CAUSE.to_owned());
                return None;
            };
            VocabTemplate::Literal(term)
        } else {
            let raw = if is_one_expression(&template) {
                template
            } else {
                with_safe_expressions(&template)
            };
            let Ok(uri) = UriTemplate::classify(&raw, TemplateNamespaces::Entities) else {
                self.log.changed(path, VOCAB_TEMPLATE_CAUSE.to_owned());
                return None;
            };
            VocabTemplate::Template(uri)
        };
        Some(VocabPropertyValue::Terms {
            terms: vec1![term],
            reading: Some(reading),
        })
    }
}
