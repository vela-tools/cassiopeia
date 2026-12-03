pub mod binding_reads;
pub mod block_structure;
pub(crate) mod compile_diagnosis;
pub mod compile_error;
pub mod contrib;
pub mod date_shift_call;
pub(crate) mod direct_form;
pub mod engine_report;
pub mod entity_ids;
pub mod error;
pub mod failure_kind;
pub mod field_path;
pub(crate) mod field_reads;
pub mod field_reference;
pub mod filter;
pub(crate) mod filter_application;
pub(crate) mod filter_call;
pub mod function;
pub(crate) mod guard_reads;
pub(crate) mod identifier;
pub mod identifier_lint;
pub mod input_reading;
pub mod item_position;
pub mod language_argument;
pub mod lexer;
pub mod namespace_reads;
pub mod numeric_value;
pub mod printed_text;
pub mod produced_identifiers;
pub(crate) mod reading_log;
pub mod record_bindings;
pub mod reference_filter;
pub mod registered_template;
pub mod registrar;
pub(crate) mod render_diagnosis;
pub(crate) mod render_zone;
pub mod resolver;
pub mod runner;
pub mod source_position;
pub mod source_rewrite;
pub(crate) mod splice;
pub mod template_input;
pub mod template_name;
pub mod template_namespaces;
pub mod template_origin;
pub mod template_shape;
pub mod time_filter_call;
pub mod top_level_names;
pub mod trailing_filter;
pub mod uri;
pub mod v4_filter;
pub mod value_expression;
pub mod vocabulary;

use crate::template::{field_reference::FieldReference, registered_template::RegisteredTemplate, template_origin::TemplateOrigin};
use derive_more::Display;
use serde::{Deserialize, Serialize};

/// A raw, uncompiled template expression exactly as it was written in a mapping document.
///
/// Kept distinct from an evaluated result so that a template that has not been through
/// `TemplateRunner::compile` cannot be mistaken for a value.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display, Serialize, Deserialize)]
#[display("{_0}")]
#[serde(transparent)]
pub struct TemplateSource(String);

impl TemplateSource {
    /// Wraps a raw template expression.
    #[must_use]
    pub fn new(source: impl Into<String>) -> TemplateSource {
        TemplateSource(source.into())
    }

    /// The expression as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The evaluation strategy chosen for one template expression, decided once at mapping load time.
///
/// Most mapping expressions are a bare field reference or a short concatenation. Recognising those
/// shapes up front lets the hot loop resolve them without entering Tera at all.
#[derive(Clone, Debug, PartialEq)]
pub enum CompiledTemplate {
    /// A literal with no interpolation, such as `Start`.
    Static(String),

    /// A single plain reference, such as `{{ field }}`, `{{ code | ascii_id }}`, or `{{ t | as_number
    /// }}`, resolved by direct lookup.
    ///
    /// A reading filter can refuse the value it reads, which fails the template, so the template's
    /// origin is kept for that failure to be reported against.
    Simple {
        /// The reference the template is.
        reference: FieldReference,
        /// The template as the mapping document wrote it, and where it is declared.
        origin: TemplateOrigin,
    },

    /// A concatenation of literals and plain references, such as `Station-{{ id }}` or `{{ t |
    /// as_number }} °C`.
    Composite {
        /// The literals and references, in the order they are written.
        parts: Vec<TemplatePart>,
        /// The template as the mapping document wrote it, and where it is declared.
        origin: TemplateOrigin,
    },

    /// A template whose whole output is one expression needing filters, arithmetic, or a guard,
    /// such as `{{ field | split(pat=" ") }}` or `{% if field %}{{ field | upper }}{% endif %}`.
    ///
    /// It resolves to the expression's value with its type intact, so an array or object a filter
    /// returns reaches the caller as that array or object rather than as its printed form; a guard
    /// that suppresses the expression resolves to null. Holds the template as registered in the
    /// Tera engine.
    Expression(RegisteredTemplate),

    /// A template that renders text around or between its expressions, such as
    /// `{% if field %}{{ field }}{% else %}none{% endif %}`, and so always resolves to a string.
    /// Holds the template as registered in the Tera engine.
    Complex(RegisteredTemplate),
}

/// One segment of a `CompiledTemplate::Composite`.
#[derive(Clone, Debug, PartialEq)]
pub enum TemplatePart {
    /// Literal text, emitted as-is.
    Static(String),

    /// A plain reference, looked up per record.
    Dynamic(FieldReference),
}

#[cfg(test)]
mod tests {
    use crate::template::TemplateSource;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_template_source_round_trips_through_json_transparently() {
        let source: TemplateSource = serde_json::from_str(r#""{{ id }}""#).unwrap();

        assert_eq!(source.as_str(), "{{ id }}");
        assert_eq!(serde_json::to_string(&source).unwrap(), r#""{{ id }}""#);
    }
}
