use crate::reading::{required_value::RequiredValue, value_refusal::ValueRefusal};
use cassiopeia_ngsi_ld::value::json_payload::JsonObject;
use serde_json::Value as JsonValue;

/// Reads text the record carries as the JSON it is written as (RFC 8259 clause 2).
///
/// Text spelling `null` reads as the null it spells; a reading that needs something else refuses it
/// as it refuses any other JSON of the wrong shape.
///
/// # Errors
/// Returns [`ValueRefusal::UnusableValue`] quoting the text, as not the `required` value, when it is
/// not JSON.
fn parse_json(text: &str, required: RequiredValue) -> Result<JsonValue, ValueRefusal> {
    serde_json::from_str(text).map_err(|_| ValueRefusal::unusable(required, text))
}

/// Reads a value the record carries as the JSON it stands for: text as the JSON value it is written
/// as, which may be the null `null` spells, and any other value as it is, every nested null kept.
///
/// # Errors
/// Returns [`ValueRefusal::UnusableValue`] quoting text that is not JSON as not
/// [`RequiredValue::Json`].
pub fn json_of(value: JsonValue) -> Result<JsonValue, ValueRefusal> {
    match value {
        JsonValue::String(text) => parse_json(&text, RequiredValue::Json),
        other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_) | JsonValue::Object(_)) => Ok(other),
    }
}

/// Reads a value the record carries as a JSON object, or the object its JSON text spells, keeping
/// every null member, for a declaration that requires `required` of it.
///
/// An empty object is kept: whether it is a value at all is the declaration's type to decide.
///
/// # Errors
/// Returns [`ValueRefusal::UnusableValue`] quoting a value that is no object as not the `required`
/// value: text as written when it is not JSON or is JSON but no object, and any other value as its
/// compact JSON text.
pub fn object_of(value: JsonValue, required: RequiredValue) -> Result<JsonObject, ValueRefusal> {
    match value {
        JsonValue::Object(object) => Ok(object),
        JsonValue::String(text) => match parse_json(&text, required)? {
            JsonValue::Object(object) => Ok(object),
            JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Array(_) => {
                Err(ValueRefusal::unusable(required, &text))
            }
        },
        other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_)) => {
            Err(ValueRefusal::unusable(required, &other.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::reading::{
        json_text::{json_of, object_of},
        required_value::RequiredValue,
        value_refusal::ValueRefusal,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    /// The object `object_of` keeps, as JSON.
    fn object(value: JsonValue) -> Result<JsonValue, ValueRefusal> {
        object_of(value, RequiredValue::JsonObject).map(JsonValue::Object)
    }

    #[test]
    fn reading_json_reads_text_as_the_json_it_spells_and_keeps_its_nulls() {
        assert_eq!(json_of(json!(r#"{"x":null}"#)), Ok(json!({"x": null})));
        assert_eq!(json_of(json!("12.5")), Ok(json!(12.5)));
        assert_eq!(json_of(json!("null")), Ok(JsonValue::Null));
        assert_eq!(json_of(json!([1, null])), Ok(json!([1, null])));
        assert_eq!(json_of(json!("nope")), Err(ValueRefusal::unusable(RequiredValue::Json, "nope")));
    }

    #[test]
    fn reading_an_object_keeps_its_null_members_whether_it_is_an_object_or_its_text() {
        assert_eq!(object(json!({"a": 1, "b": null})), Ok(json!({"a": 1, "b": null})));
        assert_eq!(object(json!(r#"{"a":null}"#)), Ok(json!({"a": null})));
        assert_eq!(object(json!({})), Ok(json!({})));
    }

    #[test]
    fn reading_an_object_refuses_a_value_that_is_no_object() {
        assert_eq!(object(json!([1])), Err(ValueRefusal::unusable(RequiredValue::JsonObject, "[1]")));
        assert_eq!(object(json!("nope")), Err(ValueRefusal::unusable(RequiredValue::JsonObject, "nope")));
        assert_eq!(object(json!("[1]")), Err(ValueRefusal::unusable(RequiredValue::JsonObject, "[1]")));
        assert_eq!(object(json!("null")), Err(ValueRefusal::unusable(RequiredValue::JsonObject, "null")));
    }

    #[test]
    fn reading_an_object_refuses_under_what_the_declaration_requires() {
        assert_eq!(
            object_of(json!(7), RequiredValue::LanguageMap),
            Err(ValueRefusal::unusable(RequiredValue::LanguageMap, "7"))
        );
    }
}
