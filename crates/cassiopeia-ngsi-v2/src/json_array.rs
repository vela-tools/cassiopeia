use crate::json_kind::JsonKind;
use serde_json::Value;

/// Reads `body` as a JSON array and returns its items, naming what was found otherwise: a body that
/// is no JSON with `not_json`, and one that is JSON but no array with `not_an_array`.
///
/// Every list a broker answers with is a JSON array, and each reader names a body that is not one in
/// its own words, so the reader gives the two defects.
///
/// A defect for a body that is no JSON writes the parser's reason into its own message, and does not
/// chain it as its source: the concise report shows the first and the last cause of a failure, so a
/// defect between the failed request and the parser's reason would be left out, and with it what the
/// body is.
///
/// # Errors
///
/// Returns what `not_json` makes of the parse failure for a body that is no JSON, and what
/// `not_an_array` makes of the body's kind for one that is no array.
pub(crate) fn json_array<E>(body: &[u8], not_json: impl FnOnce(serde_json::Error) -> E, not_an_array: impl FnOnce(JsonKind) -> E) -> Result<Vec<Value>, E> {
    match serde_json::from_slice(body).map_err(not_json)? {
        Value::Array(items) => Ok(items),
        other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => Err(not_an_array(JsonKind::from(&other))),
    }
}

#[cfg(test)]
mod tests {
    use crate::{json_array::json_array, json_kind::JsonKind};
    use pretty_assertions::assert_eq;
    use serde_json::json;

    /// What a body is found to be: its items, or the defect, named.
    fn read(body: &[u8]) -> Result<Vec<serde_json::Value>, String> {
        json_array(body, |reason| format!("no JSON: {reason}"), |found| format!("a JSON {found}"))
    }

    #[test]
    fn an_array_gives_its_items_in_order() {
        assert_eq!(read(br#"[1, "a", {}]"#), Ok(vec![json!(1), json!("a"), json!({})]));
        assert_eq!(read(b" [ ]\n"), Ok(Vec::new()));
    }

    #[test]
    fn json_that_is_no_array_is_named_by_its_kind() {
        assert_eq!(read(br#"{"error":"x"}"#), Err(format!("a JSON {}", JsonKind::Object)));
        assert_eq!(read(b"null"), Err(format!("a JSON {}", JsonKind::Null)));
    }

    #[test]
    fn a_body_that_is_no_json_is_named_with_why() {
        assert!(read(b"<html></html>").unwrap_err().starts_with("no JSON: "));
    }
}
