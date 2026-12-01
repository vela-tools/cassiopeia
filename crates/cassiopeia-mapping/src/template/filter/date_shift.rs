use cassiopeia_ngsi_ld::value::{omitted_nulls::OmittedNulls, time_reading::TimeReading, types::Value as NgsiValue};
use jiff::{
    SignedDuration,
    Span,
    Timestamp,
    ZonedDateTime,
    fmt::{strtime, temporal::SpanParser},
    tz::TimeZone,
};
use tera::{Error, Kwargs, TeraResult, Value};

/// The name a template applies the filter by.
pub const DATE_SHIFT: &str = "date_shift";

/// The argument naming the shift as an ISO 8601 duration.
pub(crate) const BY: &str = "by";

/// The argument naming the shift as a whole number of seconds.
pub const SECONDS: &str = "seconds";

/// The pattern a shifted time is written in when the call names none: RFC 3339 in UTC, to the
/// whole second.
const DEFAULT_FORMAT: &str = "%Y-%m-%dT%H:%M:%SZ";

/// The reader of ISO 8601 durations, which reads no other spelling of one, so `1h` is refused.
static DURATIONS: SpanParser = SpanParser::new();

/// How far one call of `date_shift` moves a time.
#[derive(Debug, Clone, Copy)]
enum Shift {
    /// An ISO 8601 duration, calendar units included, given as `by`.
    Duration(Span),
    /// A whole number of seconds, given as `seconds`.
    Seconds(i64),
}

impl Shift {
    /// The shift the arguments of a call give.
    ///
    /// # Errors
    /// Returns a [`tera::Error`] when the call gives neither `by` nor `seconds` or both, or when the
    /// one it gives is no ISO 8601 duration or no whole number.
    fn of(kwargs: &Kwargs) -> TeraResult<Shift> {
        match (kwargs.get::<&Value>(BY)?, kwargs.get::<&Value>(SECONDS)?) {
            (Some(by), None) => by.as_str().and_then(iso_duration).map(Shift::Duration).ok_or_else(|| {
                Error::message(format!(
                    "`{DATE_SHIFT}` could not read `{}` as an ISO 8601 duration such as `PT1H` or `-P1D`",
                    written(by)
                ))
            }),
            (None, Some(seconds)) => whole_seconds(seconds)
                .map(Shift::Seconds)
                .ok_or_else(|| Error::message(format!("`{DATE_SHIFT}` needs whole seconds, got `{}`", written(seconds)))),
            (None, None) | (Some(_), Some(_)) => Err(Error::message(format!("`{DATE_SHIFT}` needs exactly one of `{BY}` and `{SECONDS}`"))),
        }
    }

    /// `instant` moved by this shift.
    ///
    /// # Errors
    /// Returns a [`tera::Error`] when the result falls outside the times a date and time can hold.
    fn apply(self, instant: &ZonedDateTime) -> TeraResult<ZonedDateTime> {
        match self {
            Shift::Duration(span) => instant.checked_add(span),
            Shift::Seconds(seconds) => instant.checked_add(SignedDuration::from_secs(seconds)),
        }
        .map_err(|error| Error::message(format!("`{DATE_SHIFT}` cannot shift `{instant}`: {error}")))
    }
}

/// Reads `text` as an ISO 8601 duration (ISO 8601-1:2019 clause 5.5.2), negative when preceded by
/// `-` (ISO 8601-2:2019 clause 4.4.1.9), or `None` when it is no such duration.
pub(crate) fn iso_duration(text: &str) -> Option<Span> {
    DURATIONS.parse_span(text).ok()
}

/// Reads `value` as a whole number of seconds, of either sign: an integer, or a float without a
/// fraction, such as `20.0`.
fn whole_seconds(value: &Value) -> Option<i64> {
    value.as_number()?.as_integer().and_then(|whole| i64::try_from(whole).ok())
}

/// Reads `value` as an instant, in UTC, the way the `datetime` transformation reads a value.
///
/// # Errors
/// Returns a [`tera::Error`] quoting the value when it holds no instant.
fn instant(value: &Value) -> TeraResult<ZonedDateTime> {
    serde_json::to_value(value)
        .ok()
        .and_then(|json| NgsiValue::from_json(json, &mut OmittedNulls::default()))
        .and_then(|read| read.to_instant(TimeReading::default()))
        .and_then(|instant| Timestamp::new(instant.timestamp(), i32::try_from(instant.timestamp_subsec_nanos()).ok()?).ok())
        .map(|timestamp| timestamp.to_zoned_datetime(TimeZone::UTC))
        .ok_or_else(|| Error::message(format!("`{DATE_SHIFT}` could not read `{}` as a date and time", written(value))))
}

/// `value` as a failure quotes it: text as it is, a number as its digits, and any other value by
/// the name Tera gives its kind, such as `none` or `undefined`, which is what tells a failure over a
/// null or a missing field apart.
fn written(value: &Value) -> String {
    match (value.as_str(), value.as_number()) {
        (Some(text), _) => text.to_owned(),
        (None, Some(number)) => number.to_string(),
        (None, None) => value.name().to_owned(),
    }
}

/// Tera filter `date_shift`: reads a time as the `datetime` transformation reads it, moves it by
/// `by`, an ISO 8601 duration, or by `seconds`, a whole number, in UTC, so a day is 24 hours and a
/// month follows the UTC calendar, and writes it in the strftime pattern `format`, RFC 3339 in UTC
/// to the whole second when absent.
///
/// # Errors
/// Returns a [`tera::Error`] when the value holds no time the `datetime` transformation reads, the
/// call gives neither `by` nor `seconds` or both, the one it gives is not valid, the result falls
/// outside the times a date and time can hold, or `format` is no pattern.
pub fn date_shift(value: &Value, kwargs: &Kwargs) -> TeraResult<String> {
    let shift = Shift::of(kwargs)?;
    let format = kwargs.get::<&str>("format")?.unwrap_or(DEFAULT_FORMAT);
    let shifted = shift.apply(&instant(value)?)?;

    strtime::format(format, &shifted).map_err(|error| Error::message(format!("`{DATE_SHIFT}` cannot write the time in `{format}`: {error}")))
}

#[cfg(test)]
mod tests {
    use crate::template::filter::date_shift::{DATE_SHIFT, date_shift, iso_duration};
    use pretty_assertions::assert_eq;
    use std::error::Error;
    use tera::{Context, Kwargs, State, Tera, Value};

    /// What `template` renders, with `date_shift` registered, over a context whose `t` and `d` are
    /// `t` and `d`.
    fn rendered(template: &str, t: &Value, d: &Value) -> Result<String, String> {
        let mut tera = Tera::default();
        tera.register_filter(DATE_SHIFT, |value: &Value, kwargs: Kwargs, _: &State| date_shift(value, &kwargs));
        tera.add_raw_template("t", template).unwrap();
        let mut context = Context::new();
        context.insert("t", t);
        context.insert("d", d);

        tera.render("t", &context).map_err(|error| {
            let mut reason = error.to_string();
            let mut source = error.source();
            while let Some(cause) = source {
                reason.push_str(": ");
                reason.push_str(&cause.to_string());
                source = cause.source();
            }
            reason
        })
    }

    /// What `template` renders over a context whose `t` is `t`.
    fn shifted(template: &str, t: &Value) -> Result<String, String> {
        rendered(template, t, &Value::none())
    }

    #[test]
    fn an_iso_8601_duration_of_either_sign_is_read_and_another_spelling_is_not() {
        for text in ["PT1H", "-PT20S", "P1D", "P1M", "P1Y2M3DT4H5M6S", "PT0.5S"] {
            assert!(iso_duration(text).is_some(), "{text}");
        }
        for text in ["1h", "1 hour", "", "P", "20"] {
            assert!(iso_duration(text).is_none(), "{text}");
        }
    }

    #[test]
    fn an_rfc_9557_time_now_renders_is_shifted_forward_and_written_to_the_whole_second() {
        assert_eq!(
            shifted("{{ t | date_shift(by='PT1H') }}", &Value::from("2026-11-06T21:49:55.099495+00:00[UTC]")),
            Ok("2026-11-06T22:49:55Z".to_owned())
        );
    }

    #[test]
    fn an_epoch_as_text_or_as_a_number_is_shifted_backward_by_seconds_or_by_a_negative_duration() {
        assert_eq!(
            shifted("{{ t | date_shift(seconds=-20) }}", &Value::from("1794001812")),
            Ok("2026-11-06T21:49:52Z".to_owned())
        );
        assert_eq!(
            shifted("{{ t | date_shift(by='-PT20S') }}", &Value::from(1_794_001_812)),
            Ok("2026-11-06T21:49:52Z".to_owned())
        );
    }

    #[test]
    fn a_day_is_24_hours_in_utc_across_a_change_of_offset_and_a_month_follows_the_utc_calendar() {
        assert_eq!(
            shifted("{{ t | date_shift(by='P1D') }}", &Value::from("2026-11-06T22:30:00+0100")),
            Ok("2026-11-07T21:30:00Z".to_owned())
        );
        assert_eq!(
            shifted("{{ t | date_shift(by='P1D') }}", &Value::from("2026-03-28T12:00:00+01:00[Europe/Vienna]")),
            Ok("2026-03-29T11:00:00Z".to_owned())
        );
        assert_eq!(
            shifted("{{ t | date_shift(by='P1M') }}", &Value::from("2026-03-15T00:00:00Z")),
            Ok("2026-04-15T00:00:00Z".to_owned())
        );
    }

    #[test]
    fn a_format_writes_the_shifted_time_in_its_pattern() {
        assert_eq!(
            shifted("{{ t | date_shift(by='PT1H', format='%Y-%m-%d %H') }}", &Value::from("2026-03-15T00:00:00Z")),
            Ok("2026-03-15 01".to_owned())
        );
    }

    #[test]
    fn a_time_without_a_zone_is_refused_quoting_it_and_read_as_utc_once_a_z_is_appended() {
        let refused = shifted("{{ t | date_shift(seconds=0) }}", &Value::from("2026-04-03T22:00:20")).unwrap_err();
        assert!(refused.contains("could not read `2026-04-03T22:00:20` as a date and time"), "{refused}");
        assert_eq!(
            shifted("{{ (t ~ 'Z') | date_shift(seconds=0) }}", &Value::from("2026-04-03T22:00:20")),
            Ok("2026-04-03T22:00:20Z".to_owned())
        );
    }

    #[test]
    fn a_whole_number_epoch_is_read_by_its_magnitude() {
        assert!(shifted("{{ t | date_shift(seconds=0) }}", &Value::from(150_000_000)).is_err());
        assert_eq!(
            shifted("{{ t | date_shift(seconds=0) }}", &Value::from(1_794_001_812_000_i64)),
            Ok("2026-11-06T21:50:12Z".to_owned())
        );
    }

    #[test]
    fn a_duration_or_seconds_read_from_the_record_that_is_not_valid_fails_quoting_it() {
        let by = rendered("{{ t | date_shift(by=d) }}", &Value::from("2026-03-15T00:00:00Z"), &Value::from("1h")).unwrap_err();
        assert!(by.contains("could not read `1h` as an ISO 8601 duration"), "{by}");
        let seconds = rendered("{{ t | date_shift(seconds=d) }}", &Value::from("2026-03-15T00:00:00Z"), &Value::from(1.5)).unwrap_err();
        assert!(seconds.contains("needs whole seconds, got `1.5`"), "{seconds}");
    }

    #[test]
    fn a_null_or_a_missing_value_is_named_by_its_kind() {
        let null = shifted("{{ t | date_shift(seconds=0) }}", &Value::none()).unwrap_err();
        assert!(null.contains("could not read `none`"), "{null}");
        let missing = shifted("{{ absent | date_shift(seconds=0) }}", &Value::none()).unwrap_err();
        assert!(missing.contains("`undefined`"), "{missing}");
    }
}
