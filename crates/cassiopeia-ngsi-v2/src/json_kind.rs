use serde_json::Value;
use strum::Display;

/// What a JSON value is, as a body a broker answered with is described by when it is not what was
/// asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
#[strum(serialize_all = "lowercase")]
pub enum JsonKind {
    /// `null`.
    Null,
    /// `true` or `false`.
    Boolean,
    /// A number.
    Number,
    /// A string.
    String,
    /// An array.
    Array,
    /// An object.
    Object,
}

// Not derivable: the kind is read from the variant of a value of another type.
impl From<&Value> for JsonKind {
    fn from(value: &Value) -> JsonKind {
        match value {
            Value::Null => JsonKind::Null,
            Value::Bool(_) => JsonKind::Boolean,
            Value::Number(_) => JsonKind::Number,
            Value::String(_) => JsonKind::String,
            Value::Array(_) => JsonKind::Array,
            Value::Object(_) => JsonKind::Object,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::json_kind::JsonKind;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn a_kind_is_named_in_lower_case() {
        let kinds: Vec<String> = [json!(null), json!(true), json!(1), json!("a"), json!([]), json!({})]
            .iter()
            .map(|value| JsonKind::from(value).to_string())
            .collect();

        assert_eq!(kinds, ["null", "boolean", "number", "string", "array", "object"]);
    }
}
