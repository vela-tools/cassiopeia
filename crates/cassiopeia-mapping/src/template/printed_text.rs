use cassiopeia_ngsi_ld::value::number_text::number_text;
use serde_json::Value as JsonValue;
use std::borrow::Cow;

/// The text a value is printed as where a template joins it into text: a string as itself, a number
/// as its text (see [`number_text`]), and any other value as its compact JSON text.
#[must_use]
pub fn printed_text(value: &JsonValue) -> Cow<'_, str> {
    match value {
        JsonValue::String(text) => Cow::Borrowed(text),
        JsonValue::Number(number) => Cow::Owned(number_text(number)),
        other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Array(_) | JsonValue::Object(_)) => Cow::Owned(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use crate::template::printed_text::printed_text;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn a_value_prints_as_its_text_or_its_compact_json() {
        assert_eq!(printed_text(&json!("E 7/W")), "E 7/W");
        assert_eq!(printed_text(&json!(1.5)), "1.5");
        assert_eq!(printed_text(&json!(1e16)), "1e16");
        assert_eq!(printed_text(&json!(3.0)), "3.0");
        assert_eq!(printed_text(&json!(["a", "b"])), r#"["a","b"]"#);
        assert_eq!(printed_text(&json!(null)), "null");
    }
}
