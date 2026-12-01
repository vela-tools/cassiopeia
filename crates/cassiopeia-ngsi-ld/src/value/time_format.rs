//! A format a time is written in, in the strftime syntax of jiff's `strtime` module.

use crate::value::read_time::ReadTime;
use derive_more::{AsRef, Display};
use jiff::{
    Timestamp,
    fmt::strtime::{self, BrokenDownTime},
    tz::TimeZone,
};
use thiserror::Error;

/// A format a time is written in, such as `%d.%m.%Y, %H:%M`, in the strftime syntax the template
/// `date` filter writes a time with.
///
/// A format is checked once, when it is made, so reading a time in it fails only for a time that
/// does not match it.
#[derive(Debug, Clone, PartialEq, Eq, Display, AsRef)]
#[as_ref(str)]
pub struct TimeFormat(Box<str>);

/// A format the strftime syntax does not parse, such as one naming a conversion it does not know.
#[derive(Debug, Error)]
#[error("`{format}` is no strftime format")]
pub struct TimeFormatError {
    /// The format, as it was written.
    pub format: Box<str>,
    /// Why the syntax does not parse it.
    #[source]
    pub source: jiff::Error,
}

impl TryFrom<&str> for TimeFormat {
    type Error = TimeFormatError;

    fn try_from(format: &str) -> Result<TimeFormat, TimeFormatError> {
        // Writing an instant runs every conversion the format names, so a format that writes one
        // names only conversions the syntax knows.
        let probe = Timestamp::UNIX_EPOCH.to_zoned_datetime(TimeZone::UTC);
        strtime::format(format, &probe).map_err(|source| TimeFormatError {
            format: Box::from(format),
            source,
        })?;
        Ok(TimeFormat(Box::from(format)))
    }
}

impl TimeFormat {
    /// What `text` names as a time when read in this format, or `None` when it does not match.
    ///
    /// A time with an offset, a zone, or a `%s` epoch is an instant. A date read without one is a
    /// time without a zone, at midnight when the format reads no time of day. A time of day read
    /// without any part of a date is a time of day alone.
    pub(crate) fn read(&self, text: &str) -> Option<ReadTime> {
        let parsed = BrokenDownTime::parse(self.0.as_bytes(), text).ok()?;
        if parsed.timestamp().is_some() || parsed.offset().is_some() || parsed.iana_time_zone().is_some() {
            return parsed.to_zoned_datetime().ok().map(ReadTime::Instant);
        }
        if reads_a_date(&parsed) {
            return parsed.to_datetime().ok().map(ReadTime::Zoneless);
        }
        parsed.hour()?;
        parsed.to_time().ok().map(ReadTime::TimeOfDay)
    }
}

/// Whether `parsed` holds any part of a date, which a date the format reads in full needs, and which
/// a time of day alone must not drop.
fn reads_a_date(parsed: &BrokenDownTime) -> bool {
    parsed.year().is_some()
        || parsed.month().is_some()
        || parsed.day().is_some()
        || parsed.day_of_year().is_some()
        || parsed.iso_week_year().is_some()
        || parsed.iso_week().is_some()
        || parsed.sunday_based_week().is_some()
        || parsed.monday_based_week().is_some()
        || parsed.weekday().is_some()
}

#[cfg(test)]
mod tests {
    use crate::value::{read_time::ReadTime, time_format::TimeFormat};
    use jiff::civil::{date, time};
    use pretty_assertions::assert_eq;

    fn format(format: &str) -> TimeFormat {
        TimeFormat::try_from(format).unwrap()
    }

    #[test]
    fn a_format_naming_only_known_conversions_is_kept_as_written() {
        assert_eq!(format("%d.%m.%Y, %H:%M").to_string(), "%d.%m.%Y, %H:%M");
        assert_eq!(format("%Y-%m-%dT%H:%M:%S%.f%:z").as_ref(), "%Y-%m-%dT%H:%M:%S%.f%:z");
    }

    #[test]
    fn a_format_the_syntax_does_not_parse_is_refused() {
        for written in ["%d.%m.%Y %K", "%H:%M %"] {
            let refused = TimeFormat::try_from(written).unwrap_err();

            assert_eq!(refused.to_string(), format!("`{written}` is no strftime format"));
        }
    }

    #[test]
    fn a_date_and_time_read_without_a_zone_is_zoneless() {
        assert_eq!(
            format("%d.%m.%Y, %H:%M").read("06.11.2026, 22:30"),
            Some(ReadTime::Zoneless(date(2026, 11, 6).at(22, 30, 0, 0)))
        );
        assert_eq!(
            format("%d.%m.%Y").read("06.11.2026"),
            Some(ReadTime::Zoneless(date(2026, 11, 6).at(0, 0, 0, 0)))
        );
    }

    #[test]
    fn a_time_with_an_offset_is_an_instant() {
        let read = format("%d.%m.%Y %H:%M %:z").read("06.11.2026 22:30 +01:00");

        assert!(
            matches!(&read, Some(ReadTime::Instant(at)) if at.timestamp().to_string() == "2026-11-06T21:30:00Z"),
            "{read:?}"
        );
    }

    #[test]
    fn a_time_of_day_alone_is_read_without_a_date() {
        assert_eq!(format("%H:%M").read("22:30"), Some(ReadTime::TimeOfDay(time(22, 30, 0, 0))));
    }

    #[test]
    fn text_that_does_not_match_the_format_or_holds_part_of_a_date_reads_as_nothing() {
        assert_eq!(format("%d.%m.%Y, %H:%M").read("2026-11-06 22:30"), None);
        assert_eq!(format("%d.%m %H:%M").read("06.11 22:30"), None);
        assert_eq!(format("literal").read("literal"), None);
    }
}
