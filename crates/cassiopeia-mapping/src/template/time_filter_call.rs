//! The arguments a template gives a time filter, `as_datetime`, `as_date` or `as_time`, checked when
//! the mapping loads: an argument the filter does not take, a `format` the strftime syntax does not
//! parse, or a `timezone` the IANA Time Zone Database does not hold stops the mapping, where it
//! would otherwise fail on every record. A `format` or `timezone` read from the record is checked
//! when the template renders instead, where it makes the value unreadable.

use crate::template::{
    filter::time_filter::{FORMAT, TIMEZONE, TimeFilter},
    filter_call::{ArgumentValue, FilterCall, filter_calls, unquoted},
    lexer::{Lexeme, Lexer},
};
use cassiopeia_ngsi_ld::value::time_format::{TimeFormat, TimeFormatError};
use cassiopeia_time_zone::iana_time_zone::IanaTimeZone;
use strum::IntoEnumIterator;
use thiserror::Error;

/// What makes the arguments of one call of a time filter unable to read any time.
#[derive(Debug, Error)]
pub enum RefusedTimeReading {
    /// The call gives an argument the filter does not take.
    #[error("takes no argument `{argument}`")]
    UnknownArgument {
        /// The argument's name as the template writes it; template text quoted back.
        argument: String,
    },

    /// `format` is a literal the strftime syntax does not parse.
    #[error("gives `format` as `{written}`, which the strftime syntax does not parse")]
    Format {
        /// The literal's text; template text quoted back, not a format.
        written: String,
        /// Why the syntax does not parse it.
        #[source]
        source: jiff::Error,
    },

    /// `timezone` is a literal that names no zone of the IANA Time Zone Database.
    #[error("gives `timezone` as `{written}`, which is no time zone of the IANA Time Zone Database")]
    Zone {
        /// The literal's text; template text quoted back, not a zone.
        written: String,
    },
}

/// The first call of a time filter in `source` whose arguments no time could be read with, as the
/// filter and what is wrong, or `None` when every call can read one.
///
/// A template that does not lex is checked as far as it lexes, since compiling it reports the rest.
pub(crate) fn refused_time_reading(source: &str) -> Option<(TimeFilter, RefusedTimeReading)> {
    let lexemes = Lexer::new(source).map_while(Result::ok).collect::<Vec<Lexeme<'_>>>();
    TimeFilter::iter().find_map(|filter| {
        filter_calls(&lexemes, filter.into())
            .iter()
            .find_map(|call| refusal(filter, call))
            .map(|refusal| (filter, refusal))
    })
}

/// What is wrong with the arguments `call` gives `filter`, if anything.
fn refusal(filter: TimeFilter, call: &FilterCall<'_>) -> Option<RefusedTimeReading> {
    if let Some(unknown) = call.arguments.iter().find(|argument| !filter.arguments().contains(&argument.name)) {
        return Some(RefusedTimeReading::UnknownArgument {
            argument: unknown.name.to_owned(),
        });
    }
    let literal = |name: &str| match call.argument(name)?.value {
        ArgumentValue::Text(quoted) => Some(unquoted(quoted)),
        ArgumentValue::Number { .. } | ArgumentValue::Expression => None,
    };
    if let Some(Err(TimeFormatError { format, source })) = literal(FORMAT).map(TimeFormat::try_from) {
        return Some(RefusedTimeReading::Format {
            written: format.into(),
            source,
        });
    }
    literal(TIMEZONE)
        .filter(|zone| IanaTimeZone::named(zone).is_err())
        .map(|zone| RefusedTimeReading::Zone { written: zone.to_owned() })
}

#[cfg(test)]
mod tests {
    use crate::template::{
        filter::time_filter::TimeFilter,
        time_filter_call::{RefusedTimeReading, refused_time_reading},
    };
    use pretty_assertions::assert_eq;
    use std::error::Error;

    /// The filter and the message of the refusal of `source`, if it is refused.
    fn refused(source: &str) -> Option<(TimeFilter, String)> {
        refused_time_reading(source).map(|(filter, refusal)| (filter, refusal.to_string()))
    }

    #[test]
    fn a_call_giving_a_valid_literal_or_one_read_from_the_record_is_not_refused() {
        for source in [
            "{{ t | as_datetime(format='%d.%m.%Y, %H:%M', timezone='Europe/Vienna') }}",
            "{{ t | as_datetime }}",
            "{{ t | as_time(timezone=\"UTC\") }}",
            "{{ t | as_date(format='%d.%m.%Y') }}",
            "{{ t | as_datetime(timezone=zone, format=f) }}",
            "{% filter as_datetime(timezone='Europe/Vienna') %}{{ t }}{% endfilter %}",
            "{{ as_datetime }}",
        ] {
            assert!(refused(source).is_none(), "{source}");
        }
    }

    #[test]
    fn a_literal_zone_the_database_lacks_is_refused_naming_it() {
        assert_eq!(
            refused("{{ t | as_datetime(timezone='Europe/Wien') }}"),
            Some((
                TimeFilter::AsDatetime,
                "gives `timezone` as `Europe/Wien`, which is no time zone of the IANA Time Zone Database".to_owned()
            ))
        );
    }

    #[test]
    fn a_literal_format_the_syntax_does_not_parse_is_refused_with_the_reason() {
        let (filter, refusal) = refused_time_reading("{{ t | as_time(format='%H:%K') }}").unwrap();

        assert_eq!(filter, TimeFilter::AsTime);
        assert_eq!(refusal.to_string(), "gives `format` as `%H:%K`, which the strftime syntax does not parse");
        assert!(matches!(refusal, RefusedTimeReading::Format { .. }));
        assert!(refusal.source().is_some());
    }

    #[test]
    fn an_argument_the_filter_does_not_take_is_refused() {
        assert_eq!(
            refused("{{ t | as_date(timezone='Europe/Vienna') }}"),
            Some((TimeFilter::AsDate, "takes no argument `timezone`".to_owned()))
        );
        assert_eq!(
            refused("{{ t | as_datetime(zone='Europe/Vienna') }}"),
            Some((TimeFilter::AsDatetime, "takes no argument `zone`".to_owned()))
        );
    }

    #[test]
    fn the_refused_call_is_the_first_of_several() {
        assert_eq!(
            refused("{{ a | as_datetime(timezone='UTC') }} {{ b | as_datetime(timezone='Mars/Olympus') }}"),
            Some((
                TimeFilter::AsDatetime,
                "gives `timezone` as `Mars/Olympus`, which is no time zone of the IANA Time Zone Database".to_owned()
            ))
        );
    }
}
