//! The spellings of a time Cassiopeia reads when no format is stated for it.
//!
//! A byte-shape pre-dispatch inspects the separators the input actually carries and tries only the
//! one family of spellings that can match, instead of re-scanning the same string through every
//! supported spelling in sequence.

use crate::value::{epoch::epoch_of_text, read_time::ReadTime};
use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use jiff::{Timestamp, ZonedDateTime, civil, tz::TimeZone};

/// One candidate spelling of a space-separated timestamp.
///
/// The two families cannot be tried through one parser: [`NaiveDateTime::parse_from_str`] refuses a
/// trailing UTC offset, and [`DateTime::parse_from_str`] requires one. Which family an input belongs
/// to is read off its bytes before either is tried, so a naive timestamp never pays for an
/// offset-bearing parse and the other way round.
#[derive(Clone, Copy)]
enum SpaceSeparated {
    /// A spelling carrying a numeric UTC offset, which is applied to reach the instant.
    Offset(&'static str),
    /// A spelling carrying no zone at all.
    Naive(&'static str),
}

impl SpaceSeparated {
    /// Reads `s` as this spelling.
    fn parse(self, s: &str) -> Option<ReadTime> {
        match self {
            SpaceSeparated::Offset(format) => DateTime::parse_from_str(s, format)
                .ok()
                .and_then(|at| civil_of(at.naive_utc()))
                .and_then(|at| at.to_zoned_datetime(TimeZone::UTC).ok())
                .map(ReadTime::Instant),
            SpaceSeparated::Naive(format) => NaiveDateTime::parse_from_str(s, format).ok().and_then(civil_of).map(ReadTime::Zoneless),
        }
    }
}

/// The spellings a space-separated timestamp of `s`'s byte shape can have, seconds-bearing first.
///
/// Four facts decide the family, and all four are read off the bytes rather than discovered by
/// failed parses: the date separator is `/` for d/m/Y and `-` for Y-m-d, the time separator is `:`
/// or `.`, and a `+`/`-` sign or a trailing `Z` in the time half marks a UTC offset. `%.f` matches
/// the empty string, so one seconds-bearing spelling covers both a whole and a fractional second,
/// and `%#z` accepts `+00:00`, `+0000`, `+02` and `Z` alike, which is what makes an offset-bearing
/// space-separated timestamp read as the same instant as its RFC 3339 spelling.
fn space_separated_candidates(s: &str) -> &'static [SpaceSeparated] {
    let Some((date, time)) = s.split_once(' ') else {
        return &[];
    };
    let (date, time) = (date.as_bytes(), time.as_bytes());
    let zoned = time.contains(&b'+') || time.contains(&b'-') || matches!(time.last(), Some(b'Z' | b'z'));

    match (date.contains(&b'/'), time.contains(&b':'), time.contains(&b'.'), zoned) {
        (false, true, _, false) => &[SpaceSeparated::Naive("%Y-%m-%d %H:%M:%S%.f"), SpaceSeparated::Naive("%Y-%m-%d %H:%M")],
        (false, true, _, true) => &[SpaceSeparated::Offset("%Y-%m-%d %H:%M:%S%.f%#z"), SpaceSeparated::Offset("%Y-%m-%d %H:%M%#z")],
        (false, false, true, _) => &[SpaceSeparated::Naive("%Y-%m-%d %H.%M.%S")],
        (true, true, _, false) => &[SpaceSeparated::Naive("%d/%m/%Y %H:%M:%S%.f"), SpaceSeparated::Naive("%d/%m/%Y %H:%M")],
        (true, true, _, true) => &[SpaceSeparated::Offset("%d/%m/%Y %H:%M:%S%.f%#z"), SpaceSeparated::Offset("%d/%m/%Y %H:%M%#z")],
        (true, false, true, _) => &[SpaceSeparated::Naive("%d/%m/%Y %H.%M.%S")],
        (false | true, false, false, _) => &[],
    }
}

/// What `s`, already trimmed, names as a time in one of the spellings read when no format is stated,
/// or `None` when it is none of them.
///
/// A spelling with an offset, a zone or as a Unix epoch is an instant. A space-separated date and
/// time and a bare date written without a zone are read as UTC unless a zone is stated for them,
/// while an ISO 8601 date and time with a `T` and no zone names an instant only in a stated zone.
pub(crate) fn spelled(s: &str) -> Option<ReadTime> {
    let bytes = s.as_bytes();

    // RFC 9557 extends RFC 3339 with a bracketed suffix, and only that form carries a '['. It is
    // what `now()` renders and what Java's `ZonedDateTime` writes. An offset that disagrees with
    // the named zone is rejected rather than either one silently winning, and a zone without an
    // offset resolves its local time through the zone's rules, DST included.
    if bytes.contains(&b'[') {
        return s.parse::<ZonedDateTime>().ok().map(ReadTime::Instant);
    }

    // ISO 8601 is the only supported shape with a 'T'/'t' date-time separator; once one is
    // present, nothing else can match, so dispatch straight to it. RFC 3339 alone requires an
    // extended `+02:00` offset, but ISO 8601 also allows the basic `+0200` that Java's
    // `SimpleDateFormat` writes, the hour-only `+02`, and the basic `20261024T223259+0200`, so
    // the instant is read through the ISO 8601 grammar. A time without an offset or `Z` is a local
    // time, and one with a malformed offset is neither.
    if bytes.contains(&b'T') || bytes.contains(&b't') {
        return match s.parse::<Timestamp>() {
            Ok(instant) => Some(ReadTime::Instant(instant.to_zoned_datetime(TimeZone::UTC))),
            Err(_) if !carries_an_offset(s) => s.parse::<civil::DateTime>().ok().map(ReadTime::Local),
            Err(_) => None,
        };
    }

    let read = if bytes.contains(&b' ') {
        space_separated_candidates(s).iter().find_map(|candidate| candidate.parse(s))
    } else {
        bare_date(s)
    };

    // A bare number is a Unix epoch.
    read.or_else(|| epoch_of_text(s).map(|instant| ReadTime::Instant(instant.to_zoned_datetime(TimeZone::UTC))))
}

/// What `s` names as a bare date, `d/m/Y` when it holds a '/' and `Y-m-d` when it holds a '-', at
/// midnight. An all-digit run carries no date separator and cannot form a date.
fn bare_date(s: &str) -> Option<ReadTime> {
    let bytes = s.as_bytes();
    let format = if bytes.contains(&b'/') {
        "%d/%m/%Y"
    } else if bytes.contains(&b'-') {
        "%Y-%m-%d"
    } else {
        return None;
    };
    let day = NaiveDate::parse_from_str(s, format).ok()?;
    civil_of(day.and_time(NaiveTime::MIN)).map(ReadTime::Zoneless)
}

/// Whether the time half of an ISO 8601 date and time `s` carries an offset or a `Z`, well formed or
/// not.
fn carries_an_offset(s: &str) -> bool {
    s.split_once(['T', 't']).is_some_and(|(_, time)| time.contains(['+', '-', 'Z', 'z']))
}

/// The civil date and time chrono read, as jiff holds it, or `None` for a leap second, which jiff
/// does not hold.
fn civil_of(at: NaiveDateTime) -> Option<civil::DateTime> {
    civil::DateTime::new(
        i16::try_from(at.year()).ok()?,
        i8::try_from(at.month()).ok()?,
        i8::try_from(at.day()).ok()?,
        i8::try_from(at.hour()).ok()?,
        i8::try_from(at.minute()).ok()?,
        i8::try_from(at.second()).ok()?,
        i32::try_from(at.nanosecond()).ok()?,
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use crate::value::{read_time::ReadTime, time_spelling::spelled};
    use jiff::civil::date;
    use pretty_assertions::assert_eq;

    /// The instant a spelling names on its own, as RFC 3339 text in UTC.
    fn instant(s: &str) -> Option<String> {
        match spelled(s)? {
            ReadTime::Instant(at) => Some(at.timestamp().to_string()),
            other @ (ReadTime::Zoneless(_) | ReadTime::Local(_) | ReadTime::TimeOfDay(_)) => panic!("{s} is no instant: {other:?}"),
        }
    }

    #[test]
    fn every_supported_spelling_reads_after_byte_shape_dispatch() {
        for input in [
            "2023-12-25T10:30:00Z",
            "2023-12-25 10:30:00",
            "2023-12-25 10:30",
            "25/12/2023 10:30:00",
            "25/12/2023 10:30",
            "2023-12-25 10.30.00",
            "25/12/2023 10.30.00",
            "2023-12-25",
            "25/12/2023",
            "1700000000",
        ] {
            assert!(spelled(input).is_some(), "expected {input:?} to read");
        }
    }

    #[test]
    fn a_space_separated_time_and_a_bare_date_without_a_zone_are_zoneless() {
        assert_eq!(spelled("2026-11-06 22:30:00"), Some(ReadTime::Zoneless(date(2026, 11, 6).at(22, 30, 0, 0))));
        assert_eq!(spelled("06/11/2026 22:30"), Some(ReadTime::Zoneless(date(2026, 11, 6).at(22, 30, 0, 0))));
        assert_eq!(spelled("2026-11-06"), Some(ReadTime::Zoneless(date(2026, 11, 6).at(0, 0, 0, 0))));
        assert_eq!(
            spelled("2026-03-01 11:04:35.250"),
            Some(ReadTime::Zoneless(date(2026, 3, 1).at(11, 4, 35, 250_000_000)))
        );
    }

    #[test]
    fn an_iso_8601_time_without_an_offset_is_a_local_time() {
        assert_eq!(spelled("2026-11-06T22:30"), Some(ReadTime::Local(date(2026, 11, 6).at(22, 30, 0, 0))));
        assert_eq!(spelled("2026-10-24T22:32:59"), Some(ReadTime::Local(date(2026, 10, 24).at(22, 32, 59, 0))));
    }

    #[test]
    fn a_space_separated_offset_is_applied_rather_than_ignored() {
        for (input, utc) in [
            ("2026-03-01 11:04:35+00:00", "2026-03-01T11:04:35Z"),
            ("2026-03-01 11:04:35+0000", "2026-03-01T11:04:35Z"),
            ("2026-03-01 11:04:35Z", "2026-03-01T11:04:35Z"),
            ("2026-03-01 11:04:35+02:00", "2026-03-01T09:04:35Z"),
            ("2026-03-01 11:04:35-05:00", "2026-03-01T16:04:35Z"),
            ("2026-03-01 11:04+02:00", "2026-03-01T09:04:00Z"),
            ("01/03/2026 11:04:35+02:00", "2026-03-01T09:04:35Z"),
            ("2026-03-01 11:04:35.250+00:00", "2026-03-01T11:04:35.25Z"),
        ] {
            assert_eq!(instant(input).as_deref(), Some(utc), "{input}");
        }
    }

    #[test]
    fn a_t_separated_timestamp_reads_a_basic_format_offset() {
        for input in [
            "2026-10-24T22:32:59+0200",
            "2026-10-24T22:32:59.000+0200",
            "2026-10-24T22:32:59+02",
            "2026-10-24T22:32:59.000+02",
            "20261024T223259+0200",
            "2026-10-24T22:32:59+02:00",
            "2026-10-24T20:32:59Z",
            "2026-10-24T17:32:59-0300",
        ] {
            assert_eq!(instant(input).as_deref(), Some("2026-10-24T20:32:59Z"), "{input}");
        }
    }

    #[test]
    fn a_t_separated_timestamp_with_a_malformed_offset_reads_as_nothing() {
        for input in [
            "2026-10-24T22:32:59+",
            "2026-10-24T22:32:59+2",
            "2026-10-24T22:32:59+02000",
            "2026-10-24T22:32:59+02:0",
        ] {
            assert_eq!(spelled(input), None, "{input}");
        }
    }

    #[test]
    fn an_rfc_9557_timestamp_reads_its_offset_and_resolves_a_zone_without_one() {
        for (input, utc) in [
            ("2026-10-25T07:58:45.798651+00:00[UTC]", "2026-10-25T07:58:45.798651Z"),
            ("2026-10-25T07:58:45.798651Z[UTC]", "2026-10-25T07:58:45.798651Z"),
            ("2026-03-01T12:04:35+01:00[Europe/Vienna]", "2026-03-01T11:04:35Z"),
            ("2026-07-01T13:04:35+02:00[Europe/Vienna]", "2026-07-01T11:04:35Z"),
            ("2026-03-01 12:04:35+01:00[Europe/Vienna]", "2026-03-01T11:04:35Z"),
            ("2026-03-01T12:04:35+01:00[!Europe/Vienna]", "2026-03-01T11:04:35Z"),
            ("2026-03-01T12:04:35[Europe/Vienna]", "2026-03-01T11:04:35Z"),
            ("2026-07-01T13:04:35[Europe/Vienna]", "2026-07-01T11:04:35Z"),
            ("2026-10-25T02:30:00[Europe/Vienna]", "2026-10-25T00:30:00Z"),
            ("2026-03-29T02:30:00[Europe/Vienna]", "2026-03-29T01:30:00Z"),
        ] {
            assert_eq!(instant(input).as_deref(), Some(utc), "{input}");
        }
    }

    #[test]
    fn an_rfc_9557_timestamp_with_an_offset_its_zone_contradicts_reads_as_nothing() {
        for input in [
            "2026-03-01T11:04:35+02:00[UTC]",
            "2026-07-01T13:04:35+01:00[Europe/Vienna]",
            "2026-03-01T11:04:35+00:00[Not/AZone]",
            "2026-03-01T11:04:35+00:00[UTC",
        ] {
            assert_eq!(spelled(input), None, "{input}");
        }
    }

    #[test]
    fn text_that_is_no_time_and_a_bare_year_read_as_nothing() {
        for input in [
            "not a timestamp",
            "2026-03-01 not a time",
            "2026-13-01 11:04:35+00:00",
            "2026-03-01 11:04:35+",
            "06.11.2026",
            "2023",
        ] {
            assert_eq!(spelled(input), None, "{input}");
        }
    }

    #[test]
    fn a_bare_number_is_a_unix_epoch() {
        assert_eq!(instant("1775253620").as_deref(), Some("2026-04-03T22:00:20Z"));
        assert_eq!(instant("1775253620.5").as_deref(), Some("2026-04-03T22:00:20.5Z"));
    }
}
