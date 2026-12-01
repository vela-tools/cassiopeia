//! How a value is read as a time: the format it is written in, and the zone a time written without
//! one is in.
//!
//! Every reader of a time goes through here, a value read as a `DateTime`, `Date` or `Time`, an
//! `observedAt` or `expiresAt`, and a template filter reading a time alike, so a time reads by one
//! rule wherever it is read.

use crate::value::{
    end_of_day::as_start_of_day,
    epoch::epoch_of_number,
    read_time::ReadTime,
    time_format::TimeFormat,
    time_spelling::spelled,
    types::{TemporalValue, TemporalValueType, Value},
};
use chrono::{DateTime, Utc};
use jiff::tz::TimeZone;

/// How a time is read: the format it is written in, and the zone a time written without one is in.
///
/// The default reads every spelling Cassiopeia reads without a format, and a time without a zone as
/// UTC where its spelling allows that.
#[derive(Debug, Clone, Copy, Default)]
pub struct TimeReading<'a> {
    /// The format the time is written in, the only one tried; without one, every spelling
    /// Cassiopeia reads is.
    pub format: Option<&'a TimeFormat>,
    /// The zone a time written without an offset or zone of its own is in. A time with one keeps
    /// it.
    pub zone: Option<&'a TimeZone>,
}

impl TimeReading<'_> {
    /// What `text`, already trimmed, names as a time.
    ///
    /// A time of `24:00` is the end of its day, the start of the next (ISO 8601:2004 clause 4.2.3).
    fn time(self, text: &str) -> Option<ReadTime> {
        match as_start_of_day(text) {
            Some(start) => self.written(&start)?.next_day(),
            None => self.written(text),
        }
    }

    /// What `text` names as a time in the stated format, or in any spelling read without one.
    fn written(self, text: &str) -> Option<ReadTime> {
        match self.format {
            Some(format) => format.read(text),
            None => spelled(text),
        }
    }
}

impl TemporalValue {
    /// The time value of the data type `kind` `text` reads as under `reading` (ETSI GS CIM 009
    /// v1.9.1 clause 4.6.3), or `None` when it reads as none.
    ///
    /// Surrounding whitespace is no part of the time.
    #[must_use]
    pub fn read(text: &str, kind: TemporalValueType, reading: TimeReading<'_>) -> Option<TemporalValue> {
        reading.time(text.trim())?.temporal(kind, reading.zone)
    }
}

impl Value {
    /// The time value of the data type `kind` this value reads as under `reading`, or `None` when it
    /// reads as none.
    ///
    /// Text is read as [`TemporalValue::read`] reads it. A number is a Unix epoch, unless a format is
    /// stated, which reads the digits it is written with, such as `20261106` in `%Y%m%d`. A time
    /// value is the instant it holds. No other shape holds a time.
    #[must_use]
    pub fn to_temporal(&self, kind: TemporalValueType, reading: TimeReading<'_>) -> Option<TemporalValue> {
        match self {
            Value::Temporal(temporal) => Some(TemporalValue::new(kind, temporal.instant())),
            Value::String(text) => TemporalValue::read(text, kind, reading),
            Value::Number(number) => match reading.format {
                Some(_) => TemporalValue::read(&self.to_string(), kind, reading),
                None => epoch_of_number(number)
                    .map(|instant| ReadTime::Instant(instant.to_zoned_datetime(TimeZone::UTC)))?
                    .temporal(kind, reading.zone),
            },
            Value::Boolean(_) | Value::Geospatial(_) | Value::Array(_) | Value::Object(_) => None,
        }
    }

    /// The instant this value reads as under `reading`: the instant of the `DateTime` it reads as
    /// (see [`Value::to_temporal`]), or `None` when it reads as none.
    #[must_use]
    pub fn to_instant(&self, reading: TimeReading<'_>) -> Option<DateTime<Utc>> {
        self.to_temporal(TemporalValueType::DateTime, reading).map(|temporal| temporal.instant())
    }
}

#[cfg(test)]
mod tests {
    use crate::value::{
        time_format::TimeFormat,
        time_reading::TimeReading,
        types::{TemporalValue, TemporalValueType, Value},
    };
    use jiff::tz::{self, TimeZone};
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn vienna() -> TimeZone {
        tz::db().get("Europe/Vienna").unwrap()
    }

    /// The text of the time value of the data type `kind` `text` reads as in `format` and `zone`.
    fn read(text: &str, kind: TemporalValueType, format: Option<&str>, zone: Option<&TimeZone>) -> Option<String> {
        let format = format.map(|format| TimeFormat::try_from(format).unwrap());
        let reading = TimeReading { format: format.as_ref(), zone };
        TemporalValue::read(text, kind, reading).map(|temporal| temporal.text().to_string())
    }

    /// The Vienna air-quality table's format.
    const TABLE: Option<&str> = Some("%d.%m.%Y, %H:%M");

    #[test]
    fn a_local_time_in_a_stated_format_and_zone_is_written_in_utc() {
        let zone = Some(&vienna());

        for (text, utc) in [
            ("06.11.2026, 22:30", "2026-11-06T21:30:00Z"),
            ("06.07.2026, 22:30", "2026-07-06T20:30:00Z"),
            ("06.11.2026, 24:00", "2026-11-06T23:00:00Z"),
            ("25.10.2026, 02:30", "2026-10-25T00:30:00Z"),
            ("29.03.2026, 02:30", "2026-03-29T01:30:00Z"),
            (" 06.11.2026, 22:30 ", "2026-11-06T21:30:00Z"),
        ] {
            assert_eq!(read(text, TemporalValueType::DateTime, TABLE, zone).as_deref(), Some(utc), "{text}");
        }
    }

    #[test]
    fn a_time_past_the_end_of_its_day_or_in_another_spelling_is_unreadable_in_a_stated_format() {
        for text in ["06.11.2026, 24:30", "2026-11-06 22:30", "06.11.2026"] {
            assert_eq!(read(text, TemporalValueType::DateTime, TABLE, Some(&vienna())), None, "{text}");
        }
    }

    #[test]
    fn a_zone_alone_reads_every_spelling_and_keeps_an_offset_a_time_carries() {
        let zone = Some(&vienna());

        assert_eq!(
            read("2026-11-06 22:30:00", TemporalValueType::DateTime, None, zone).as_deref(),
            Some("2026-11-06T21:30:00Z")
        );
        assert_eq!(
            read("2026-11-06T22:30", TemporalValueType::DateTime, None, zone).as_deref(),
            Some("2026-11-06T21:30:00Z")
        );
        assert_eq!(
            read("2026-11-06T22:30:00+00:00", TemporalValueType::DateTime, None, zone).as_deref(),
            Some("2026-11-06T22:30:00Z")
        );
        assert_eq!(
            read("2026-11-06 24:00", TemporalValueType::DateTime, None, zone).as_deref(),
            Some("2026-11-06T23:00:00Z")
        );
    }

    #[test]
    fn without_a_zone_a_space_separated_time_is_utc_and_an_iso_8601_local_time_is_unreadable() {
        assert_eq!(
            read("2026-11-06 22:30:00", TemporalValueType::DateTime, None, None).as_deref(),
            Some("2026-11-06T22:30:00Z")
        );
        assert_eq!(read("2026-11-06T22:30", TemporalValueType::DateTime, None, None), None);
        assert_eq!(
            read("2026-11-06T24:00:00Z", TemporalValueType::DateTime, None, None).as_deref(),
            Some("2026-11-07T00:00:00Z")
        );
    }

    #[test]
    fn utc_stated_as_the_zone_reads_a_local_time_as_utc() {
        let utc = tz::db().get("UTC").unwrap();

        assert_eq!(
            read("2026-11-06 22:30:00", TemporalValueType::DateTime, None, Some(&utc)).as_deref(),
            Some("2026-11-06T22:30:00Z")
        );
    }

    #[test]
    fn a_time_reads_its_zone_only_when_it_holds_a_date() {
        let zone = Some(&vienna());

        assert_eq!(read("22:30", TemporalValueType::Time, Some("%H:%M"), zone), None);
        assert_eq!(read("22:30", TemporalValueType::Time, Some("%H:%M"), None).as_deref(), Some("22:30:00Z"));
        assert_eq!(read("2026-11-06 22:30:00", TemporalValueType::Time, None, zone).as_deref(), Some("21:30:00Z"));
    }

    #[test]
    fn a_date_in_a_stated_format_is_its_day() {
        assert_eq!(
            read("06.11.2026", TemporalValueType::Date, Some("%d.%m.%Y"), None).as_deref(),
            Some("2026-11-06")
        );
        assert_eq!(read("06.11.2026, 24:00", TemporalValueType::Date, TABLE, None).as_deref(), Some("2026-11-07"));
    }

    #[test]
    fn a_number_is_an_epoch_unless_a_format_reads_its_digits() {
        let format = TimeFormat::try_from("%Y%m%d").unwrap();
        let digits = Value::try_from(json!(20_261_106)).unwrap();
        let epoch = Value::try_from(json!(1_775_253_620)).unwrap();

        assert_eq!(
            digits
                .to_temporal(
                    TemporalValueType::Date,
                    TimeReading {
                        format: Some(&format),
                        zone: None
                    }
                )
                .map(|date| date.text().to_string())
                .as_deref(),
            Some("2026-11-06")
        );
        assert_eq!(
            epoch.to_instant(TimeReading::default()).map(|instant| instant.to_rfc3339()).as_deref(),
            Some("2026-04-03T22:00:20+00:00")
        );
        assert_eq!(Value::try_from(json!(2026)).unwrap().to_instant(TimeReading::default()), None);
    }

    #[test]
    fn a_time_value_reads_as_the_instant_it_holds_and_no_other_shape_reads_as_one() {
        let instant = Value::try_from(json!("2026-04-03T22:00:20Z"))
            .unwrap()
            .to_instant(TimeReading::default())
            .unwrap();
        let held = Value::Temporal(TemporalValue::Date(instant));

        assert_eq!(
            held.to_temporal(TemporalValueType::Time, TimeReading::default()),
            Some(TemporalValue::Time(instant))
        );
        for value in [json!(true), json!(["2026-04-03T22:00:20Z"]), json!({"at": "2026-04-03T22:00:20Z"})] {
            assert_eq!(Value::try_from(value.clone()).unwrap().to_instant(TimeReading::default()), None, "{value}");
        }
    }
}
