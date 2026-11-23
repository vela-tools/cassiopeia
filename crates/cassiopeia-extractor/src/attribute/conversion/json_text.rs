use crate::attribute::conversion::source_parts::{SourceParts, is_absent};
use cassiopeia_mapping::reading::{
    json_text::{json_of, object_of},
    required_value::RequiredValue,
    value_refusal::ValueRefusal,
};
use cassiopeia_ngsi_ld::value::json_payload::JsonObject;
use serde_json::Value as JsonValue;

/// Reads every part as the JSON it stands for (see [`json_of`]), turning a part that is absent (see
/// [`is_absent`]) into a null, so the parts keep their positions and an absent one is left out as
/// any null part is.
///
/// # Errors
/// Returns [`ValueRefusal::UnusableValue`] quoting the first text part that is not JSON.
pub(crate) fn decode_parts(parts: SourceParts) -> Result<SourceParts, ValueRefusal> {
    parts
        .into_iter()
        .map(|part| if is_absent(&part) { Ok(JsonValue::Null) } else { json_of(part) })
        .collect()
}

/// Reads a value as a JSON object, or the object its JSON text spells, keeping every null member,
/// for a declaration that requires `required` of it, or `Ok(None)` when the value is absent (see
/// [`is_absent`]).
///
/// # Errors
/// Returns the refusal of a value that is no object (see [`object_of`]).
pub(crate) fn read_object(value: JsonValue, required: RequiredValue) -> Result<Option<JsonObject>, ValueRefusal> {
    if is_absent(&value) {
        return Ok(None);
    }
    object_of(value, required).map(Some)
}

#[cfg(test)]
mod tests {
    use crate::attribute::conversion::json_text::{decode_parts, read_object};
    use cassiopeia_mapping::reading::{required_value::RequiredValue, value_refusal::ValueRefusal};
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use smallvec::smallvec;

    /// The object a reading kept, as JSON.
    fn object(value: JsonValue) -> Result<Option<JsonValue>, ValueRefusal> {
        read_object(value, RequiredValue::JsonObject).map(|object| object.map(JsonValue::Object))
    }

    #[test]
    fn reading_an_object_keeps_its_null_members() {
        assert_eq!(object(json!({"a": 1, "b": null})), Ok(Some(json!({"a": 1, "b": null}))));
    }

    #[test]
    fn reading_an_object_from_its_text_keeps_its_null_members() {
        assert_eq!(object(json!(r#"{"a":null}"#)), Ok(Some(json!({"a": null}))));
    }

    #[test]
    fn reading_an_object_refuses_a_value_that_is_no_object() {
        assert_eq!(object(json!([1])), Err(ValueRefusal::unusable(RequiredValue::JsonObject, "[1]")));
        assert_eq!(object(json!("nope")), Err(ValueRefusal::unusable(RequiredValue::JsonObject, "nope")));
    }

    #[test]
    fn reading_an_object_from_blank_text_reads_nothing() {
        assert_eq!(object(json!("  ")), Ok(None));
    }

    #[test]
    fn reading_an_empty_object_keeps_it() {
        assert_eq!(object(json!({})), Ok(Some(json!({}))));
    }

    #[test]
    fn reading_a_null_object_reads_nothing() {
        assert_eq!(object(JsonValue::Null), Ok(None));
    }

    #[test]
    fn reading_an_object_refuses_text_spelling_null() {
        assert_eq!(object(json!("null")), Err(ValueRefusal::unusable(RequiredValue::JsonObject, "null")));
    }

    #[test]
    fn decoding_parts_turns_an_absent_part_into_a_null_in_its_position() {
        assert_eq!(
            decode_parts(smallvec![json!(""), json!("[1]"), JsonValue::Null, json!("null")]),
            Ok(smallvec![JsonValue::Null, json!([1]), JsonValue::Null, JsonValue::Null])
        );
    }
}
