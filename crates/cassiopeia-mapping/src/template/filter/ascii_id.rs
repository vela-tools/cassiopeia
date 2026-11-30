use crate::template::printed_text::printed_text;
use deunicode::deunicode;
use serde_json::Value as JsonValue;
use unicode_normalization::UnicodeNormalization;

/// Builds the byte-classification table: `true` for every byte in `[A-Za-z0-9_-]`.
const fn build_allowed_table() -> [bool; 256] {
    let mut table = [false; 256];
    let mut byte: u8 = 0;
    loop {
        let is_digit = byte >= b'0' && byte <= b'9';
        let is_upper = byte >= b'A' && byte <= b'Z';
        let is_lower = byte >= b'a' && byte <= b'z';
        if is_digit || is_upper || is_lower || byte == b'-' || byte == b'_' {
            table[byte as usize] = true;
        }
        if byte == u8::MAX {
            break;
        }
        byte += 1;
    }
    table
}

/// Whether a byte is allowed in a cleaned identifier, looked up in a compile-time table.
const ALLOWED_BYTE: [bool; 256] = build_allowed_table();

/// The identifier segment `text` cleans to, the rule of the `ascii_id` filter and of the segment
/// after the type in the `urn:ngsi-ld:<Type>:<id>` an identity mints.
///
/// Only `[A-Za-z0-9_-]` is kept. Text that is not all ASCII is transliterated with `deunicode` and
/// NFC-normalized before the same characters are kept, so `München Hbf` gives `MunchenHbf`. Text
/// with no letter or digit left gives empty text: a placeholder such as `-` or `—` (transliterated
/// to `--`) names no record, and keeping it would merge every record that carries it into one
/// entity.
#[must_use]
pub fn ascii_id(text: &str) -> String {
    let cleaned = kept_characters(text);
    if cleaned.chars().any(char::is_alphanumeric) { cleaned } else { String::new() }
}

/// The characters of `text` the `ascii_id` filter keeps, without the rule that text with no letter
/// or digit left cleans to nothing: what one piece of literal text contributes to an identifier
/// cleaned as a whole, such as `-` in `-{{ x }}`, whose letters and digits only the reference can
/// give.
///
/// Only `[A-Za-z0-9_-]` is kept. All-ASCII text takes a fast path that skips transliteration and
/// Unicode normalization entirely, and is returned untouched when it is already clean; any other
/// text is transliterated with `deunicode` and NFC-normalized first.
#[must_use]
pub fn kept_characters(text: &str) -> String {
    if text.is_ascii() {
        if text.bytes().all(|byte| ALLOWED_BYTE[byte as usize]) {
            return text.to_owned();
        }
        return text.bytes().filter(|&byte| ALLOWED_BYTE[byte as usize]).map(char::from).collect();
    }

    deunicode(text)
        .nfc()
        .filter(|character| character.is_alphanumeric() || *character == '-' || *character == '_')
        .collect()
}

/// The identifier segment a value cleans to, as an identity cleans what its template resolves to:
/// text as itself, null as no identifier, and any other value as its compact JSON text, so `1.5`
/// gives `15` and `["a", "b"]` gives `ab`.
#[must_use]
pub fn ascii_id_of(value: &JsonValue) -> String {
    match value {
        JsonValue::Null => String::new(),
        JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Array(_) | JsonValue::Object(_) => ascii_id(&printed_text(value)),
    }
}

#[cfg(test)]
mod tests {
    use crate::template::filter::ascii_id::{ascii_id, ascii_id_of, kept_characters};
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn every_text_row_of_the_ascii_id_table_holds() {
        for (input, output) in [
            ("E7W", "E7W"),
            ("E 7/W", "E7W"),
            ("München Hbf", "MunchenHbf"),
            ("A—B", "A--B"),
            ("-a", "-a"),
            ("_7_", "_7_"),
            ("-", ""),
            ("—", ""),
            ("!?", ""),
            ("_", ""),
        ] {
            assert_eq!(ascii_id(input), output, "{input:?}");
        }
    }

    #[test]
    fn the_kept_characters_of_literal_text_keep_a_placeholder_that_names_nothing() {
        for (input, output) in [("-", "-"), (".", ""), (" - ", "-"), ("ü", "u")] {
            assert_eq!(kept_characters(input), output, "{input:?}");
        }
    }

    #[test]
    fn a_number_and_a_boolean_are_cleaned_as_their_json_text() {
        assert_eq!(ascii_id_of(&json!(1.5)), "15");
        assert_eq!(ascii_id_of(&json!(true)), "true");
    }

    #[test]
    fn an_array_and_an_object_are_cleaned_as_their_json_text() {
        assert_eq!(ascii_id_of(&json!(["a", "b"])), "ab");
        assert_eq!(ascii_id_of(&json!({"a": 1})), "a1");
    }

    #[test]
    fn null_names_no_identifier() {
        assert_eq!(ascii_id_of(&json!(null)), "");
    }

    #[test]
    fn text_is_cleaned_as_itself() {
        assert_eq!(ascii_id_of(&json!("München Hbf")), "MunchenHbf");
    }

    #[test]
    fn already_clean_ascii_is_returned_unchanged() {
        assert_eq!(ascii_id("hello-world_42"), "hello-world_42");
    }

    #[test]
    fn a_disallowed_ascii_byte_is_dropped() {
        assert_eq!(ascii_id("hello world"), "helloworld");
    }

    #[test]
    fn several_disallowed_ascii_bytes_are_dropped() {
        assert_eq!(ascii_id("  a!b@c  "), "abc");
    }

    #[test]
    fn non_ascii_is_transliterated() {
        assert_eq!(ascii_id("München"), "Munchen");
    }

    #[test]
    fn empty_input_stays_empty() {
        assert_eq!(ascii_id(""), "");
    }

    #[test]
    fn a_leading_run_of_symbols_and_underscores_is_preserved() {
        assert_eq!(ascii_id("---___aaa"), "---___aaa");
    }

    #[test]
    fn a_long_clean_run_survives_intact() {
        let input = "abcdefghijklmnopqrstuvwxyz0123456789_-";
        assert_eq!(ascii_id(input), input);
    }

    #[test]
    fn a_disallowed_byte_in_the_middle_is_removed() {
        assert_eq!(ascii_id("abcdefg!hijklmno"), "abcdefghijklmno");
    }

    #[test]
    fn text_that_cleans_to_separators_alone_is_empty() {
        assert_eq!(ascii_id("- _ -"), "");
        assert_eq!(ascii_id("–"), "");
        assert_eq!(ascii_id("\"\""), "");
    }
}
