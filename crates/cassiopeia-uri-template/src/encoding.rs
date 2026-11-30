use crate::{non_text_shape::NonTextShape, not_text::NotText};
use cassiopeia_ngsi_ld::value::number_text::number_text;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value as JsonValue;
use std::borrow::Cow;
use unicode_normalization::{IsNormalized, UnicodeNormalization, is_nfc_quick};

/// Every character a value inserted into a URI is percent-encoded for: everything but what RFC 3986
/// clause 3.3 admits unencoded in a path segment (`pchar`), which is the unreserved characters
/// (clause 2.3), the sub-delims (clause 2.2), `:` and `@`.
///
/// `/`, `?`, `#` and `%` are always encoded, so an inserted value never adds a path segment, a query
/// or a fragment, and never forms a percent-encoding by accident. Since `%` itself is encoded, two
/// different values never encode to the same text. A value encoded this way inside
/// `urn:ngsi-ld:<Type>:` keeps the URN valid, as RFC 8141 clause 2 defines the namespace-specific
/// string as `pchar *(pchar / "/")`.
const OUTSIDE_PATH_SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b'!')
    .remove(b'$')
    .remove(b'&')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')')
    .remove(b'*')
    .remove(b'+')
    .remove(b',')
    .remove(b';')
    .remove(b'=')
    .remove(b':')
    .remove(b'@');

/// The text a value inserted into a URI template stands for, before it is encoded, or `None` when
/// it names nothing.
///
/// Text is used as it is and a number as its text (`7`, `2.5`, see [`number_text`]). Null and empty text name
/// nothing, which makes the URI they are inserted into absent.
///
/// # Errors
/// Returns [`NotText`] naming the shape of a boolean, an array or an object.
pub fn inserted_text(value: &JsonValue) -> Result<Option<Cow<'_, str>>, NotText> {
    match value {
        JsonValue::Null => Ok(None),
        JsonValue::String(text) if text.is_empty() => Ok(None),
        JsonValue::String(text) => Ok(Some(Cow::Borrowed(text))),
        JsonValue::Number(number) => Ok(Some(Cow::Owned(number_text(number)))),
        JsonValue::Bool(_) => Err(NotText(NonTextShape::Boolean)),
        JsonValue::Array(_) => Err(NotText(NonTextShape::Array)),
        JsonValue::Object(_) => Err(NotText(NonTextShape::Object)),
    }
}

/// The URI text a value inserted into a URI template becomes, or `None` when it names nothing.
///
/// The value's text (see [`inserted_text`]) is normalized to NFC, so composed and decomposed
/// spellings of one character give one URI, and every byte of its UTF-8 outside RFC 3986 `pchar` is
/// percent-encoded with uppercase hex (see [`encode_text`]).
///
/// # Errors
/// Returns [`NotText`] naming the shape of a boolean, an array or an object.
pub fn encode_inserted(value: &JsonValue) -> Result<Option<Cow<'_, str>>, NotText> {
    Ok(inserted_text(value)?.map(|text| match text {
        Cow::Borrowed(text) => encode_text(text),
        // A number's text is written in digits, `-`, `.` and `e`, every one of them a `pchar`, so it
        // needs no encoding.
        owned @ Cow::Owned(_) => owned,
    }))
}

/// Encodes text by the rule of [`encode_inserted`]: normalized to NFC, then percent-encoded outside
/// `pchar`. Text that needs neither is borrowed as it is.
#[must_use]
pub fn encode_text(text: &str) -> Cow<'_, str> {
    if text.is_ascii() || matches!(is_nfc_quick(text.chars()), IsNormalized::Yes) {
        return Cow::from(utf8_percent_encode(text, OUTSIDE_PATH_SEGMENT));
    }
    let normalized: String = text.nfc().collect();
    Cow::Owned(utf8_percent_encode(&normalized, OUTSIDE_PATH_SEGMENT).to_string())
}

#[cfg(test)]
mod tests {
    use crate::{encoding::encode_inserted, non_text_shape::NonTextShape, not_text::NotText};
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    /// What `value` encodes to, as owned text.
    fn encoded(value: &JsonValue) -> Option<String> {
        encode_inserted(value).unwrap().map(String::from)
    }

    macro_rules! encodes {
        ($($name:ident: $value:expr => $expected:expr;)*) => {
            $(
                #[test]
                fn $name() {
                    assert_eq!(encoded(&$value).as_deref(), Some($expected));
                }
            )*
        };
    }

    encodes! {
        unreserved_text_is_kept: json!("A-17") => "A-17";
        a_space_is_encoded: json!("A 17") => "A%2017";
        a_slash_is_encoded_so_it_adds_no_path_segment: json!("A/17") => "A%2F17";
        composed_text_is_encoded_from_its_utf8: json!("München") => "M%C3%BCnchen";
        decomposed_text_is_normalized_before_it_is_encoded: json!("Mu\u{308}nchen") => "M%C3%BCnchen";
        a_percent_sign_is_encoded_so_it_forms_no_encoding: json!("50%") => "50%25";
        a_colon_and_an_at_sign_are_kept: json!("a:b@c") => "a:b@c";
        a_query_and_a_fragment_delimiter_are_encoded: json!("x?y#z") => "x%3Fy%23z";
        every_sub_delimiter_is_kept: json!("!$&'()*+,;=") => "!$&'()*+,;=";
        an_integer_is_its_json_text: json!(7) => "7";
        a_decimal_is_its_json_text: json!(2.5) => "2.5";
        a_large_float_is_written_as_the_engine_writes_it: json!(1e16) => "1e16";
        an_integral_float_keeps_its_fraction: json!(3.0) => "3.0";
    }

    #[test]
    fn null_and_empty_text_name_nothing() {
        assert_eq!(encoded(&json!(null)), None);
        assert_eq!(encoded(&json!("")), None);
    }

    #[test]
    fn a_boolean_an_array_and_an_object_are_refused_naming_their_shape() {
        let refusals = [json!(true), json!([1]), json!({})].map(|value| encode_inserted(&value).map(|_| ()).unwrap_err());

        assert_eq!(
            refusals,
            [NotText(NonTextShape::Boolean), NotText(NonTextShape::Array), NotText(NonTextShape::Object)]
        );
        assert_eq!(refusals.map(|refusal| refusal.0.to_string()), ["a boolean", "an array", "an object"]);
    }

    #[test]
    fn two_distinct_values_never_encode_to_the_same_text() {
        let values = [
            json!("A-17"),
            json!("A 17"),
            json!("A/17"),
            json!("München"),
            json!("50%"),
            json!("a:b@c"),
            json!("x?y#z"),
            json!("!$&'()*+,;="),
            json!(7),
            json!(2.5),
            json!("A%2017"),
            json!("A%252017"),
        ];

        for (index, first) in values.iter().enumerate() {
            for second in values.iter().skip(index + 1) {
                assert_ne!(encoded(first), encoded(second), "{first} and {second}");
            }
        }
    }
}
