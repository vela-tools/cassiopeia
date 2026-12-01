//! What a text names as a time before the data type it is read as, and the zone a time written
//! without one is in, settle the time value it becomes.

use crate::value::types::{TemporalValue, TemporalValueType};
use chrono::{DateTime, TimeZone as _, Utc};
use jiff::{
    Timestamp,
    ToSpan,
    ZonedDateTime,
    civil::{self, Date},
    tz::TimeZone,
};

/// The day a time of day read without a date is held on: a `Time` value writes only its time of day,
/// so the day is never written.
const TIME_OF_DAY_DATE: Date = civil::date(1970, 1, 1);

/// What a text names as a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReadTime {
    /// An instant the text fixes itself: with an offset, a zone, or as a Unix epoch.
    Instant(ZonedDateTime),
    /// A date, at a time of day or at midnight, written without a zone in a spelling that reads as
    /// UTC unless a zone is stated for it: a space-separated date and time, a bare date, or any time
    /// read in a stated format.
    Zoneless(civil::DateTime),
    /// An ISO 8601 date and time written with a `T` and no zone, a local time (ISO 8601:2004 clause
    /// 4.3.2), which names an instant only in a zone stated for it.
    Local(civil::DateTime),
    /// A time of day without a date, which only a stated format reads.
    TimeOfDay(civil::Time),
}

impl ReadTime {
    /// This time one day on, as a time written `24:00` is read: the end of its day, which is the
    /// start of the next one. A time of day without a date has no day to end, so `24:00` alone is
    /// the midnight it is read as.
    pub(crate) fn next_day(self) -> Option<ReadTime> {
        match self {
            ReadTime::Instant(at) => at.checked_add(1.day()).ok().map(ReadTime::Instant),
            ReadTime::Zoneless(at) => at.checked_add(1.day()).ok().map(ReadTime::Zoneless),
            ReadTime::Local(at) => at.checked_add(1.day()).ok().map(ReadTime::Local),
            time_of_day @ ReadTime::TimeOfDay(_) => Some(time_of_day),
        }
    }

    /// The time value of the data type `kind` this time is read as, a time written without a zone
    /// read in `zone`, or `None` when it names no such value (ETSI GS CIM 009 v1.9.1 clause 4.6.3).
    ///
    /// A `Date` is the day the time is written on whatever the zone, since a calendar day names no
    /// instant; an instant's `Date` is its day in UTC. A time of day without a date is a `Time` only
    /// when no zone is stated: a zone's offset depends on the date, so the time names no instant in
    /// it. A `DateTime` needs a date.
    pub(crate) fn temporal(self, kind: TemporalValueType, zone: Option<&TimeZone>) -> Option<TemporalValue> {
        match (kind, self) {
            (TemporalValueType::Date, ReadTime::Zoneless(at)) => as_utc(at).map(TemporalValue::Date),
            (TemporalValueType::Date, ReadTime::Local(at)) => zone.and_then(|_| as_utc(at)).map(TemporalValue::Date),
            (TemporalValueType::Time, ReadTime::TimeOfDay(at)) => match zone {
                None => as_utc(at.to_datetime(TIME_OF_DAY_DATE)).map(TemporalValue::Time),
                Some(_) => None,
            },
            (TemporalValueType::DateTime | TemporalValueType::Date, ReadTime::TimeOfDay(_)) => None,
            (kind, read @ (ReadTime::Instant(_) | ReadTime::Zoneless(_) | ReadTime::Local(_))) => {
                read.instant(zone).and_then(utc).map(|instant| TemporalValue::new(kind, instant))
            }
        }
    }

    /// The instant this time names, a time written without a zone read in `zone`, or in UTC when no
    /// zone is stated and the spelling allows it.
    ///
    /// A local time that `zone` skips, as clocks change to summer time, is moved on by the length of
    /// the gap, and one it passes twice, as they change back, takes the earlier offset: the
    /// compatible disambiguation of RFC 5545, which an RFC 9557 timestamp naming a zone without an
    /// offset is resolved by too.
    fn instant(self, zone: Option<&TimeZone>) -> Option<Timestamp> {
        match self {
            ReadTime::Instant(at) => Some(at.timestamp()),
            ReadTime::Zoneless(at) => zone.unwrap_or(&TimeZone::UTC).to_ambiguous_timestamp(at).compatible().ok(),
            ReadTime::Local(at) => zone?.to_ambiguous_timestamp(at).compatible().ok(),
            ReadTime::TimeOfDay(_) => None,
        }
    }
}

/// The instant `at` names read in UTC.
fn as_utc(at: civil::DateTime) -> Option<DateTime<Utc>> {
    TimeZone::UTC.to_ambiguous_timestamp(at).compatible().ok().and_then(utc)
}

/// `instant` as chrono holds it, or `None` when chrono cannot.
pub(crate) fn utc(instant: Timestamp) -> Option<DateTime<Utc>> {
    let nanoseconds = instant.as_nanosecond();
    let per_second = 1_000_000_000_i128;
    let seconds = i64::try_from(nanoseconds.div_euclid(per_second)).ok()?;
    let subsecond = u32::try_from(nanoseconds.rem_euclid(per_second)).ok()?;
    Utc.timestamp_opt(seconds, subsecond).single()
}

#[cfg(test)]
mod tests {
    use crate::value::{
        read_time::ReadTime,
        types::{TemporalValue, TemporalValueType},
    };
    use jiff::{
        Timestamp,
        civil::{date, time},
        tz::{self, TimeZone},
    };
    use pretty_assertions::assert_eq;

    /// The text of the time value of the data type `kind` `read` is read as in `zone`.
    fn written(read: ReadTime, kind: TemporalValueType, zone: Option<&TimeZone>) -> Option<String> {
        read.temporal(kind, zone).map(|temporal| temporal.text().to_string())
    }

    fn vienna() -> TimeZone {
        tz::db().get("Europe/Vienna").unwrap()
    }

    #[test]
    fn a_zoneless_time_is_read_in_the_stated_zone_and_in_utc_without_one() {
        let at = ReadTime::Zoneless(date(2026, 11, 6).at(22, 30, 0, 0));

        assert_eq!(
            written(at.clone(), TemporalValueType::DateTime, Some(&vienna())).as_deref(),
            Some("2026-11-06T21:30:00Z")
        );
        assert_eq!(written(at.clone(), TemporalValueType::Time, Some(&vienna())).as_deref(), Some("21:30:00Z"));
        assert_eq!(written(at, TemporalValueType::DateTime, None).as_deref(), Some("2026-11-06T22:30:00Z"));
    }

    #[test]
    fn a_local_time_names_an_instant_only_in_a_stated_zone() {
        let at = ReadTime::Local(date(2026, 11, 6).at(22, 30, 0, 0));

        assert_eq!(
            written(at.clone(), TemporalValueType::DateTime, Some(&vienna())).as_deref(),
            Some("2026-11-06T21:30:00Z")
        );
        assert_eq!(written(at.clone(), TemporalValueType::DateTime, None), None);
        assert_eq!(written(at, TemporalValueType::Date, None), None);
    }

    #[test]
    fn a_date_is_the_day_a_time_is_written_on_whatever_the_zone() {
        let early = ReadTime::Zoneless(date(2026, 11, 6).at(0, 30, 0, 0));

        assert_eq!(written(early, TemporalValueType::Date, Some(&vienna())).as_deref(), Some("2026-11-06"));
    }

    #[test]
    fn an_instant_keeps_its_own_offset_whatever_the_zone() {
        let at = ReadTime::Instant("2026-11-06T22:30:00Z".parse::<Timestamp>().unwrap().to_zoned_datetime(TimeZone::UTC));

        assert_eq!(
            written(at, TemporalValueType::DateTime, Some(&vienna())).as_deref(),
            Some("2026-11-06T22:30:00Z")
        );
    }

    #[test]
    fn a_time_of_day_is_a_time_only_without_a_zone() {
        let at = ReadTime::TimeOfDay(time(22, 30, 0, 0));

        assert_eq!(written(at.clone(), TemporalValueType::Time, None).as_deref(), Some("22:30:00Z"));
        assert_eq!(written(at.clone(), TemporalValueType::Time, Some(&vienna())), None);
        assert_eq!(written(at.clone(), TemporalValueType::DateTime, None), None);
        assert_eq!(written(at, TemporalValueType::Date, None), None);
    }

    #[test]
    fn a_skipped_local_time_moves_on_by_the_gap_and_a_repeated_one_takes_the_earlier_offset() {
        let skipped = ReadTime::Zoneless(date(2026, 3, 29).at(2, 30, 0, 0));
        let repeated = ReadTime::Zoneless(date(2026, 10, 25).at(2, 30, 0, 0));

        assert_eq!(
            written(skipped, TemporalValueType::DateTime, Some(&vienna())).as_deref(),
            Some("2026-03-29T01:30:00Z")
        );
        assert_eq!(
            written(repeated, TemporalValueType::DateTime, Some(&vienna())).as_deref(),
            Some("2026-10-25T00:30:00Z")
        );
    }

    #[test]
    fn the_next_day_is_the_same_local_time_a_calendar_day_on() {
        let midnight = date(2026, 3, 29).at(0, 0, 0, 0);
        let in_vienna = midnight.to_zoned_datetime(vienna()).unwrap();

        assert_eq!(
            ReadTime::Instant(in_vienna)
                .next_day()
                .and_then(|read| read.temporal(TemporalValueType::DateTime, None)),
            Some(TemporalValue::DateTime(
                chrono::DateTime::parse_from_rfc3339("2026-03-29T22:00:00Z").unwrap().into()
            ))
        );
        assert_eq!(
            ReadTime::Zoneless(midnight).next_day(),
            Some(ReadTime::Zoneless(date(2026, 3, 30).at(0, 0, 0, 0)))
        );
        assert_eq!(ReadTime::TimeOfDay(time(0, 0, 0, 0)).next_day(), Some(ReadTime::TimeOfDay(time(0, 0, 0, 0))));
    }
}
