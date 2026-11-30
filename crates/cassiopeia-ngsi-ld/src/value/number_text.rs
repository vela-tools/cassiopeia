use serde_json::Number;

/// The text a JSON number stands for where a template inserts it into text: an integer in its
/// digits, and a float as the template engine writes one, its shortest digits that read back as the
/// same float, with `.0` kept on an integral value and an exponent from the seventeenth digit on,
/// such as `2.5`, `3.0` or `1e16`.
///
/// Tera writes a float through Rust's `Debug`, so writing it the same way here makes a value
/// Cassiopeia inserts itself read exactly as the engine would insert it, whichever of the two
/// renders a template. A reading that converts a value to text, such as `as_string`, writes a float
/// in its shortest decimal form instead (see
/// [`Value::into_text`](crate::value::types::Value::into_text)).
#[must_use]
pub fn number_text(number: &Number) -> String {
    match number.as_f64() {
        Some(float) if number.is_f64() => format!("{float:?}"),
        Some(_) | None => number.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use crate::value::number_text::number_text;
    use pretty_assertions::assert_eq;
    use serde_json::{Number, Value, json};

    fn text(value: &Value) -> String {
        let Value::Number(number) = value else {
            panic!("expected a number, got {value}");
        };
        number_text(number)
    }

    #[test]
    fn an_integer_is_its_digits() {
        assert_eq!(
            [json!(7), json!(-12), json!(u64::MAX)].map(|value| text(&value)),
            ["7", "-12", "18446744073709551615"]
        );
    }

    #[test]
    fn a_float_is_written_as_the_engine_writes_it() {
        for float in [2.5, 3.0, 1e16, 1.5e-7, 123_456_789.0, 0.1, -0.0] {
            assert_eq!(number_text(&Number::from_f64(float).unwrap()), format!("{float:?}"), "{float}");
        }
        assert_eq!(text(&json!(1e16)), "1e16");
        assert_eq!(text(&json!(3.0)), "3.0");
    }
}
