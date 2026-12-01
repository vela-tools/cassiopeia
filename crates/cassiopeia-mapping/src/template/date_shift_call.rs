//! The arguments a template gives the `date_shift` filter, checked when the mapping loads: a call
//! that no record could shift a time by stops the mapping, where it would otherwise fail on every
//! record. An argument read from the record is checked when the template renders instead.

use crate::template::{
    filter::date_shift::{BY, DATE_SHIFT, SECONDS, iso_duration},
    filter_call::{ArgumentValue, FilterCall, filter_calls, unquoted},
    lexer::{Lexeme, Lexer},
};
use thiserror::Error;

/// What makes the arguments of one call of `date_shift` unable to shift any time.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RefusedShift {
    /// The call gives neither `by` nor `seconds`.
    #[error("gives neither `by` nor `seconds`: give one, such as `by='PT1H'` or `seconds=-20`")]
    NoShift,

    /// The call gives both `by` and `seconds`.
    #[error("gives both `by` and `seconds`: give one")]
    TwoShifts,

    /// `by` is a literal that is no ISO 8601 duration.
    #[error("gives `by` as `{written}`, which is no ISO 8601 duration such as `PT1H` or `-P1D`")]
    Duration {
        /// The literal as the template writes it; template text quoted back, not a duration.
        written: String,
    },

    /// `seconds` is a literal that is no whole number.
    #[error("gives `seconds` as `{written}`, which is no whole number")]
    Seconds {
        /// The literal as the template writes it; template text quoted back, not a number.
        written: String,
    },
}

/// What is wrong with the arguments of the first call of `date_shift` in `source` that no record
/// could shift a time by, or `None` when every call can shift one.
///
/// A `by` or `seconds` the call reads from the record is not checked here, since only the record
/// holds its value. A template that does not lex is checked as far as it lexes, since compiling it
/// reports the rest.
pub(crate) fn refused_shift(source: &str) -> Option<RefusedShift> {
    let lexemes = Lexer::new(source).map_while(Result::ok).collect::<Vec<Lexeme<'_>>>();
    filter_calls(&lexemes, DATE_SHIFT).iter().find_map(refusal)
}

/// What is wrong with the arguments of `call`, if anything.
fn refusal(call: &FilterCall<'_>) -> Option<RefusedShift> {
    let given = |name: &str| call.argument(name).map(|argument| argument.value);
    match (given(BY), given(SECONDS)) {
        (None, None) => Some(RefusedShift::NoShift),
        (Some(_), Some(_)) => Some(RefusedShift::TwoShifts),
        (Some(ArgumentValue::Text(quoted)), None) => {
            let text = unquoted(quoted);
            iso_duration(text).is_none().then(|| RefusedShift::Duration { written: text.to_owned() })
        }
        (Some(number @ ArgumentValue::Number { .. }), None) => number.literal().map(|written| RefusedShift::Duration { written }),
        (None, Some(ArgumentValue::Number { digits, .. })) if is_whole(digits) => None,
        (None, Some(literal @ (ArgumentValue::Number { .. } | ArgumentValue::Text(_)))) => literal.literal().map(|written| RefusedShift::Seconds { written }),
        (Some(ArgumentValue::Expression), None) | (None, Some(ArgumentValue::Expression)) => None,
    }
}

/// Whether the digits of a number literal write a whole number: no fraction, or one of zeros only,
/// as `20.0`, which the filter reads as `20` too.
fn is_whole(digits: &str) -> bool {
    digits.split_once('.').is_none_or(|(_, fraction)| fraction.bytes().all(|digit| digit == b'0'))
}

#[cfg(test)]
mod tests {
    use crate::template::date_shift_call::{RefusedShift, refused_shift};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_call_giving_one_valid_shift_or_one_read_from_the_record_is_not_refused() {
        for source in [
            "{{ t | date_shift(by='PT1H') }}",
            "{{ t | date_shift(by=\"-P1D\", format='%Y') }}",
            "{{ t | date_shift(seconds=-20) }}",
            "{{ t | date_shift(seconds=20) }}",
            "{{ t | date_shift(seconds=20.0) }}",
            "{{ t | date_shift(by=d) }}",
            "{{ t | date_shift(seconds=s | int) }}",
            "{% filter date_shift(by='PT1H') %}{{ t }}{% endfilter %}",
            "{{ date_shift }}",
        ] {
            assert_eq!(refused_shift(source), None, "{source}");
        }
    }

    #[test]
    fn a_call_giving_neither_shift_or_both_is_refused() {
        assert_eq!(refused_shift("{{ t | date_shift() }}"), Some(RefusedShift::NoShift));
        assert_eq!(refused_shift("{{ t | date_shift }}"), Some(RefusedShift::NoShift));
        assert_eq!(refused_shift("{{ t | date_shift(format='%Y') }}"), Some(RefusedShift::NoShift));
        assert_eq!(refused_shift("{{ t | date_shift(by='PT1H', seconds=5) }}"), Some(RefusedShift::TwoShifts));
    }

    #[test]
    fn a_literal_by_that_is_no_iso_8601_duration_is_refused_quoting_it() {
        assert_eq!(
            refused_shift("{{ t | date_shift(by='1h') }}"),
            Some(RefusedShift::Duration { written: "1h".to_owned() })
        );
        assert_eq!(
            refused_shift("{{ t | date_shift(by=5) }}"),
            Some(RefusedShift::Duration { written: "5".to_owned() })
        );
    }

    #[test]
    fn a_literal_seconds_that_is_no_whole_number_is_refused_quoting_it() {
        assert_eq!(
            refused_shift("{{ t | date_shift(seconds=1.5) }}"),
            Some(RefusedShift::Seconds { written: "1.5".to_owned() })
        );
        assert_eq!(
            refused_shift("{{ t | date_shift(seconds='5') }}"),
            Some(RefusedShift::Seconds { written: "'5'".to_owned() })
        );
    }

    #[test]
    fn the_refused_call_is_the_first_of_several() {
        assert_eq!(
            refused_shift("{{ a | date_shift(by='PT1H') }} {{ b | date_shift(by='1h') }}"),
            Some(RefusedShift::Duration { written: "1h".to_owned() })
        );
    }

    #[test]
    fn a_refusal_says_what_to_give() {
        assert_eq!(
            RefusedShift::NoShift.to_string(),
            "gives neither `by` nor `seconds`: give one, such as `by='PT1H'` or `seconds=-20`"
        );
        assert_eq!(
            RefusedShift::Duration { written: "1h".to_owned() }.to_string(),
            "gives `by` as `1h`, which is no ISO 8601 duration such as `PT1H` or `-P1D`"
        );
    }
}
