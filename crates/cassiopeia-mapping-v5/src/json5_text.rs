use lazy_regex::regex_is_match;
use serde_json::Value as JsonValue;
use std::fmt::{Display, Formatter, Result as FmtResult};

/// The indent of one level of nesting.
const INDENT: &str = "    ";

/// A JSON value written as the JSON5 text of a mapping document, in the layout `mapping format`
/// gives a document: four spaces of indent, a trailing comma after every member of a container that
/// spans lines, keys unquoted where they are identifiers, and strings escaped as JSON escapes them.
///
/// A container whose every value is a scalar or an empty container is written on one line, such as
/// `{ a: 1, b: "x" }` or `["a", "b"]`; every other container spans lines, one member to a line.
pub(crate) struct Json5Text<'v> {
    /// The value written.
    value: &'v JsonValue,
    /// How deep the value is nested, which its closing line is indented by.
    depth: usize,
}

impl<'v> Json5Text<'v> {
    /// The text of `value`, written at the top level.
    pub(crate) const fn new(value: &'v JsonValue) -> Json5Text<'v> {
        Json5Text { value, depth: 0 }
    }

    /// The text of `value`, nested `depth` levels deep.
    const fn nested(value: &'v JsonValue, depth: usize) -> Json5Text<'v> {
        Json5Text { value, depth }
    }
}

/// Whether `value` holds no other value: a scalar, or an empty container.
fn is_flat(value: &JsonValue) -> bool {
    match value {
        JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) => true,
        JsonValue::Array(items) => items.is_empty(),
        JsonValue::Object(members) => members.is_empty(),
    }
}

/// Writes `text` as a JSON string, escaped as JSON escapes it, which JSON5 reads as the same text.
fn write_string(formatter: &mut Formatter<'_>, text: &str) -> FmtResult {
    write!(formatter, "{}", JsonValue::String(text.to_owned()))
}

/// Writes `key` as an object key: bare when it is an ASCII identifier, which JSON5 reads unquoted,
/// and as a string otherwise, such as `"pt-BR"` or `"@none"`.
fn write_key(formatter: &mut Formatter<'_>, key: &str) -> FmtResult {
    if regex_is_match!(r"^[A-Za-z_$][A-Za-z0-9_$]*$", key) {
        formatter.write_str(key)
    } else {
        write_string(formatter, key)
    }
}

/// Writes one member of a container: its key, when it has one, and its value.
fn write_member(formatter: &mut Formatter<'_>, key: Option<&str>, value: &JsonValue, depth: usize) -> FmtResult {
    if let Some(key) = key {
        write_key(formatter, key)?;
        formatter.write_str(": ")?;
    }
    write!(formatter, "{}", Json5Text::nested(value, depth))
}

/// Writes a container of `members` between `open` and `close`: empty as the two brackets, on one
/// line when every value is flat, with `padding` inside the brackets, and otherwise one member to a
/// line, `depth` levels deep.
fn write_container<'m>(
    formatter: &mut Formatter<'_>,
    (open, close, padding): (&str, &str, &str),
    members: &[(Option<&'m str>, &'m JsonValue)],
    depth: usize,
) -> FmtResult {
    if members.is_empty() {
        formatter.write_str(open)?;
        return formatter.write_str(close);
    }
    if members.iter().all(|(_, value)| is_flat(value)) {
        formatter.write_str(open)?;
        formatter.write_str(padding)?;
        for (index, (key, value)) in members.iter().enumerate() {
            if index > 0 {
                formatter.write_str(", ")?;
            }
            write_member(formatter, *key, value, depth)?;
        }
        formatter.write_str(padding)?;
        return formatter.write_str(close);
    }
    formatter.write_str(open)?;
    formatter.write_str("\n")?;
    for (key, value) in members {
        formatter.write_str(&INDENT.repeat(depth + 1))?;
        write_member(formatter, *key, value, depth + 1)?;
        formatter.write_str(",\n")?;
    }
    formatter.write_str(&INDENT.repeat(depth))?;
    formatter.write_str(close)
}

// Manual because the layout decides per container whether it spans lines, which no derive or
// serializer offers.
impl Display for Json5Text<'_> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        match self.value {
            JsonValue::Null => formatter.write_str("null"),
            JsonValue::Bool(value) => write!(formatter, "{value}"),
            JsonValue::Number(number) => write!(formatter, "{number}"),
            JsonValue::String(text) => write_string(formatter, text),
            JsonValue::Array(items) => {
                let members = items.iter().map(|item| (None, item)).collect::<Vec<(Option<&str>, &JsonValue)>>();
                write_container(formatter, ("[", "]", ""), &members, self.depth)
            }
            JsonValue::Object(object) => {
                let members = object
                    .iter()
                    .map(|(key, value)| (Some(key.as_str()), value))
                    .collect::<Vec<(Option<&str>, &JsonValue)>>();
                write_container(formatter, ("{", "}", " "), &members, self.depth)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::json5_text::Json5Text;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn text(value: &serde_json::Value) -> String {
        Json5Text::new(value).to_string()
    }

    #[test]
    fn a_container_of_flat_values_is_written_on_one_line_and_any_other_spans_lines() {
        assert_eq!(text(&json!({ "a": 1, "b": "x" })), r#"{ a: 1, b: "x" }"#);
        assert_eq!(text(&json!(["a", "b"])), r#"["a", "b"]"#);
        assert_eq!(text(&json!({ "a": { "b": true } })), "{\n    a: { b: true },\n}");
        assert_eq!(text(&json!([{ "a": null }])), "[\n    { a: null },\n]");
    }

    #[test]
    fn an_empty_container_is_written_as_its_brackets() {
        assert_eq!(text(&json!({})), "{}");
        assert_eq!(text(&json!([])), "[]");
        assert_eq!(text(&json!({ "a": {}, "b": [] })), "{ a: {}, b: [] }");
    }

    #[test]
    fn a_key_that_is_no_identifier_is_quoted() {
        assert_eq!(
            text(&json!({ "pt-BR": "x", "temperature": "y", "@none": "z" })),
            r#"{ "pt-BR": "x", temperature: "y", "@none": "z" }"#
        );
    }

    #[test]
    fn a_string_is_escaped_as_json_escapes_it() {
        assert_eq!(text(&json!("a \"quote\"\nand a line")), r#""a \"quote\"\nand a line""#);
    }
}
