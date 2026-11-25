use serde_json::Value as JsonValue;
use strum::Display;

/// What a JSON value is, as a refusal names what a declaration found where it needed another
/// shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display)]
pub enum JsonShape {
    /// `null`.
    #[strum(to_string = "null")]
    Null,
    /// `true` or `false`.
    #[strum(to_string = "a boolean")]
    Boolean,
    /// A number.
    #[strum(to_string = "a number")]
    Number,
    /// A string.
    #[strum(to_string = "a string")]
    String,
    /// An array.
    #[strum(to_string = "an array")]
    Array,
    /// An object.
    #[strum(to_string = "an object")]
    Object,
}

// Manual because each JSON value is the shape of its variant, which no derive maps across types.
impl From<&JsonValue> for JsonShape {
    fn from(value: &JsonValue) -> JsonShape {
        match value {
            JsonValue::Null => JsonShape::Null,
            JsonValue::Bool(_) => JsonShape::Boolean,
            JsonValue::Number(_) => JsonShape::Number,
            JsonValue::String(_) => JsonShape::String,
            JsonValue::Array(_) => JsonShape::Array,
            JsonValue::Object(_) => JsonShape::Object,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::refusal::json_shape::JsonShape;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn every_json_value_is_named_by_its_shape() {
        let shapes = [json!(null), json!(true), json!(1.5), json!("a"), json!([1]), json!({ "a": 1 })]
            .iter()
            .map(|value| JsonShape::from(value).to_string())
            .collect::<Vec<_>>();

        assert_eq!(shapes, ["null", "a boolean", "a number", "a string", "an array", "an object"]);
    }
}
