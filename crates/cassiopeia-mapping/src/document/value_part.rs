use crate::template::TemplateSource;
use serde_json::Value as JsonValue;

/// One part of a list-form value, such as `" "` in `["{{ street }}", " ", "{{ no }}"]`.
///
/// Exists for mapping format v4 only, whose `source` may be a list of parts joined into one value,
/// and is removed with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValuePart {
    /// A part written as text: a template, or literal text without template syntax.
    Template(TemplateSource),
    /// A part that is not text, taken as its JSON text, which no template reads.
    Literal(JsonValue),
}
