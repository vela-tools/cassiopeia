use serde_json::Number;

/// The JSON number a source's numeric text stands for: an integer while the text is a whole number
/// that fits an `i64`, otherwise the `f64` nearest the text.
///
/// A whole number read as an integer keeps every digit, where an `f64` rounds one past 2^53, and
/// reaches a template as `1`, not `1.0`, so an identifier built from it is the same whichever format
/// the number came from.
///
/// Returns `None` for text that is no number, and for one whose `f64` is not finite, such as `inf`
/// or `NaN`, which JSON cannot represent.
#[must_use]
pub fn json_number(text: &str) -> Option<Number> {
    if let Ok(integer) = text.parse::<i64>() {
        return Some(integer.into());
    }
    text.parse::<f64>().ok().and_then(Number::from_f64)
}

#[cfg(test)]
mod tests {
    use crate::number_text::json_number;
    use pretty_assertions::assert_eq;
    use serde_json::Number;

    #[test]
    fn a_whole_number_is_an_integer() {
        assert_eq!(json_number("1"), Some(Number::from(1)));
        assert_eq!(json_number("-42"), Some(Number::from(-42)));
    }

    #[test]
    fn a_whole_number_past_two_to_the_fifty_third_keeps_every_digit() {
        assert_eq!(json_number("9007199254740993"), Some(Number::from(9_007_199_254_740_993_i64)));
    }

    #[test]
    fn a_whole_number_past_the_integer_range_is_the_nearest_double() {
        assert_eq!(json_number("99999999999999999999"), Number::from_f64(1e20));
    }

    #[test]
    fn a_number_with_a_fraction_or_an_exponent_is_the_nearest_double() {
        assert_eq!(json_number("2.50"), Number::from_f64(2.5));
        assert_eq!(json_number("46.05690000000"), Number::from_f64(46.0569));
        assert_eq!(json_number("1.0"), Number::from_f64(1.0));
        assert_eq!(json_number("1e3"), Number::from_f64(1000.0));
    }

    #[test]
    fn text_that_is_no_number_gives_none() {
        assert_eq!(json_number(""), None);
        assert_eq!(json_number("12a"), None);
        assert_eq!(json_number("1,5"), None);
    }

    #[test]
    fn a_number_json_cannot_represent_gives_none() {
        assert_eq!(json_number("inf"), None);
        assert_eq!(json_number("-infinity"), None);
        assert_eq!(json_number("NaN"), None);
    }
}
