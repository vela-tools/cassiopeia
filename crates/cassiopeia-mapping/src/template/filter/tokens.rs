use cassiopeia_ngsi_ld::value::number_text::number_text;
use serde_json::Value as JsonValue;

/// Appends the tokens `value` holds to `tokens`, the rule of the `tokens` filter and of the
/// identifiers a `ListRelationship` reads from its source.
///
/// Text is split on runs of whitespace and commas, and blank tokens are dropped, so they cannot
/// mint an empty URN. An array contributes its items, a nested array its own items, recursively. A
/// number gives its text as one token. Null, a boolean and an object contribute nothing.
pub fn collect_tokens(value: &JsonValue, tokens: &mut Vec<String>) {
    match value {
        JsonValue::Array(items) => {
            for item in items {
                collect_tokens(item, tokens);
            }
        }
        JsonValue::String(text) => tokens.extend(text.split(is_separator).filter(|token| !token.is_empty()).map(str::to_string)),
        JsonValue::Number(number) => tokens.push(number_text(number)),
        JsonValue::Null | JsonValue::Bool(_) | JsonValue::Object(_) => {}
    }
}

/// Whether `character` separates two tokens.
const fn is_separator(character: char) -> bool {
    character.is_whitespace() || character == ','
}

#[cfg(test)]
mod tests {
    use crate::template::filter::tokens::collect_tokens;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    /// The tokens `value` holds.
    fn tokens(value: &JsonValue) -> Vec<String> {
        let mut tokens = Vec::new();
        collect_tokens(value, &mut tokens);
        tokens
    }

    #[test]
    fn every_row_of_the_tokens_table_holds() {
        for (input, output) in [
            (json!("744 777"), json!(["744", "777"])),
            (json!("744,777"), json!(["744", "777"])),
            (json!(" 744 ,, 777 "), json!(["744", "777"])),
            (json!(["a b", "c"]), json!(["a", "b", "c"])),
            (json!(["744", 320, null, true]), json!(["744", "320"])),
            (json!(" , "), json!([])),
        ] {
            assert_eq!(json!(tokens(&input)), output, "{input}");
        }
    }

    #[test]
    fn a_number_gives_its_text_as_one_token() {
        assert_eq!(tokens(&json!(320)), ["320"]);
        assert_eq!(tokens(&json!([1e16, 3.0])), ["1e16", "3.0"]);
    }

    #[test]
    fn a_nested_array_gives_its_own_items() {
        assert_eq!(tokens(&json!([["744", ["777"]], "320"])), ["744", "777", "320"]);
    }

    #[test]
    fn an_object_item_gives_nothing() {
        assert_eq!(tokens(&json!(["744", {"code": "777"}])), ["744"]);
    }

    #[test]
    fn empty_tokens_between_separators_are_skipped() {
        assert_eq!(tokens(&json!("744,  ,777")), ["744", "777"]);
    }

    #[test]
    fn whitespace_outside_ascii_separates_tokens() {
        assert_eq!(tokens(&json!("744\u{a0}777\t320")), ["744", "777", "320"]);
    }

    #[test]
    fn null_a_boolean_and_an_object_give_no_token() {
        for value in [json!(null), json!(false), json!({"a": "b"})] {
            assert_eq!(tokens(&value), [] as [String; 0], "{value}");
        }
    }
}
