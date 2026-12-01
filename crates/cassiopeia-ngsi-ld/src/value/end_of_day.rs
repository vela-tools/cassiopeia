//! A time of day written `24:00`, the end of the day it ends.
//!
//! ISO 8601:2004 clause 4.2.3 writes the end of a day as `24:00`, the same instant as `00:00` of the
//! next day. No date-time parser Cassiopeia reads with admits an hour of 24, so a text holding
//! `24:00` is read as the `00:00` that starts its day, then moved a day on. Seconds and a fraction
//! may follow, as long as both are zero: any other time past `24:00`, such as `24:30` or
//! `24:00:01`, names no time of day and stays unreadable.

/// The hour and minutes the end of a day is written with.
const END_OF_DAY: &str = "24:00";

/// `text` with the `24:00` it writes as the end of a day rewritten as the `00:00` that starts it, or
/// `None` when it writes no such time.
///
/// `24:00` counts only as a time of its own: not preceded by a digit or by the `:` that would make it
/// the minutes and seconds of another hour, followed by nothing but zero seconds and a zero
/// fraction, and then by no further digit.
pub(crate) fn as_start_of_day(text: &str) -> Option<String> {
    let start = text.match_indices(END_OF_DAY).map(|(start, _)| start).find(|&start| ends_a_day(text, start))?;
    let (before, after) = text.split_at(start);
    Some(format!("{before}00{}", after.get(2..)?))
}

/// Whether the `24:00` written at byte `start` of `text` stands alone as the end of a day.
fn ends_a_day(text: &str, start: usize) -> bool {
    let bytes = text.as_bytes();
    let preceded = start
        .checked_sub(1)
        .and_then(|before| bytes.get(before))
        .is_some_and(|&byte| byte.is_ascii_digit() || byte == b':');
    let rest = bytes.get(start + END_OF_DAY.len()..).unwrap_or_default();
    !preceded && zero_seconds_and_fraction(rest).is_some_and(|rest| !rest.first().is_some_and(u8::is_ascii_digit))
}

/// What follows the zero seconds and zero fraction that may open `rest`, or `None` when it opens
/// with seconds or a fraction that are not zero.
fn zero_seconds_and_fraction(rest: &[u8]) -> Option<&[u8]> {
    let rest = match rest {
        [b':', b'0', b'0', after @ ..] => after,
        [b':', ..] => return None,
        whole => whole,
    };
    match rest {
        [b'.' | b',', fraction @ ..] if fraction.first().is_some_and(u8::is_ascii_digit) => {
            let digits = fraction.iter().take_while(|byte| byte.is_ascii_digit()).count();
            let (digits, after) = fraction.split_at(digits);
            digits.iter().all(|&digit| digit == b'0').then_some(after)
        }
        other => Some(other),
    }
}

#[cfg(test)]
mod tests {
    use crate::value::end_of_day::as_start_of_day;
    use pretty_assertions::assert_eq;

    #[test]
    fn the_end_of_a_day_is_written_as_the_start_of_it() {
        for (text, start) in [
            ("06.11.2026, 24:00", "06.11.2026, 00:00"),
            ("2026-11-06 24:00:00", "2026-11-06 00:00:00"),
            ("2026-11-06T24:00:00.000Z", "2026-11-06T00:00:00.000Z"),
            ("2026-11-06T24:00,0+01:00", "2026-11-06T00:00,0+01:00"),
            ("24:00", "00:00"),
            ("24:00, 06.11.2026", "00:00, 06.11.2026"),
        ] {
            assert_eq!(as_start_of_day(text).as_deref(), Some(start), "{text}");
        }
    }

    #[test]
    fn a_time_past_the_end_of_a_day_or_a_longer_number_is_left_alone() {
        for text in [
            "06.11.2026, 24:30",
            "2026-11-06 24:00:01",
            "2026-11-06T24:00:00.5Z",
            "06.11.2026, 124:00",
            "06.11.2026, 24:001",
            "06.11.2026, 22:30",
            "06.11.2026, 12:24:00",
            "2024:00",
        ] {
            assert_eq!(as_start_of_day(text), None, "{text}");
        }
    }
}
