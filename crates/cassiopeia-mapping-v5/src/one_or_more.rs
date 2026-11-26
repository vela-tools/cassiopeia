use serde_json::Value as JsonValue;

/// One value written as itself, and several as an array of them, as v5 text writes a `type`, a
/// `dataModel`, a `scope`, an `object` and a `vocab` holding one value or several.
pub(crate) fn one_or_more(mut values: Vec<JsonValue>) -> JsonValue {
    match values.len() {
        1 => values.swap_remove(0),
        _ => JsonValue::Array(values),
    }
}

#[cfg(test)]
mod tests {
    use crate::one_or_more::one_or_more;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn one_value_is_written_as_itself_and_several_as_an_array() {
        assert_eq!(one_or_more(vec![json!("a")]), json!("a"));
        assert_eq!(one_or_more(vec![json!("a"), json!("b")]), json!(["a", "b"]));
    }
}
