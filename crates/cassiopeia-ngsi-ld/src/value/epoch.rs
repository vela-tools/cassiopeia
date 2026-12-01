//! A Unix epoch count read as the instant it counts to.

use crate::value::{parsing::parse_float, types::Number};
use jiff::Timestamp;
use num_traits::ToPrimitive;

/// The unit a Unix epoch number is counted in, read off its magnitude.
///
/// A source writes an epoch as seconds, milliseconds or nanoseconds without saying which, so the
/// unit is inferred: a present-day instant is about 1.7e9 seconds, 1.7e12 milliseconds or 1.7e18
/// nanoseconds, and the bands below separate those orders of magnitude. A magnitude below the
/// seconds band is a year, a count or an identifier rather than an instant.
#[derive(Clone, Copy)]
enum EpochUnit {
    Seconds,
    Milliseconds,
    Nanoseconds,
}

impl EpochUnit {
    /// The unit a whole epoch count of `whole` is in, or `None` when it is too small to be one.
    const fn of(whole: i64) -> Option<EpochUnit> {
        match whole.unsigned_abs() {
            0..200_000_000 => None,
            200_000_000..100_000_000_000 => Some(EpochUnit::Seconds),
            100_000_000_000..100_000_000_000_000 => Some(EpochUnit::Milliseconds),
            100_000_000_000_000.. => Some(EpochUnit::Nanoseconds),
        }
    }

    /// How many nanoseconds one count of this unit spans.
    const fn nanoseconds(self) -> u32 {
        match self {
            EpochUnit::Seconds => 1_000_000_000,
            EpochUnit::Milliseconds => 1_000_000,
            EpochUnit::Nanoseconds => 1,
        }
    }
}

/// The instant the number `number` counts to as a Unix epoch, in seconds, milliseconds or
/// nanoseconds, the unit inferred from its magnitude, or `None` when it is too small to be an epoch.
///
/// A JSON source writes an epoch as a number as often as as text, and both must denote the same
/// instant. A fractional number keeps its fraction down to the precision the float carries.
pub(crate) fn epoch_of_number(number: &Number) -> Option<Timestamp> {
    match *number {
        Number::Integer(whole) => whole_epoch(whole),
        Number::Float(value) => fractional_epoch(value.get()),
    }
}

/// The instant text spelling a number counts to as a Unix epoch (see [`epoch_of_number`]).
///
/// A whole number is read exactly, since a nanosecond epoch exceeds what an `f64` holds; one with a
/// fraction, such as `1775253620.5`, keeps it rather than being truncated to the whole second.
pub(crate) fn epoch_of_text(text: &str) -> Option<Timestamp> {
    match text.parse::<i64>() {
        Ok(whole) => whole_epoch(whole),
        Err(_) => parse_float(text).and_then(fractional_epoch),
    }
}

/// Reads a whole epoch count, exactly.
fn whole_epoch(whole: i64) -> Option<Timestamp> {
    let unit = EpochUnit::of(whole)?;
    Timestamp::from_nanosecond(i128::from(whole) * i128::from(unit.nanoseconds())).ok()
}

/// Reads an epoch count that may carry a fraction, its unit decided by its whole part.
fn fractional_epoch(value: f64) -> Option<Timestamp> {
    let unit = EpochUnit::of(value.trunc().to_i64()?)?;
    Timestamp::from_nanosecond((value * f64::from(unit.nanoseconds())).round().to_i128()?).ok()
}

#[cfg(test)]
mod tests {
    use crate::value::{
        epoch::{epoch_of_number, epoch_of_text},
        finite_float::FiniteFloat,
        types::Number,
    };
    use jiff::{SignedDuration, Timestamp};
    use pretty_assertions::assert_eq;

    /// A float number, which every literal here is finite enough to be.
    fn float(value: f64) -> Number {
        Number::Float(FiniteFloat::try_from(value).unwrap())
    }

    /// The instant `2026-04-03T22:00:20Z`, 1775253620 seconds after the epoch.
    fn epoch_instant() -> Timestamp {
        Timestamp::from_second(1_775_253_620).unwrap()
    }

    #[test]
    fn an_epoch_number_reads_the_same_instant_in_seconds_milliseconds_and_nanoseconds() {
        assert_eq!(epoch_of_number(&Number::Integer(1_775_253_620)), Some(epoch_instant()));
        assert_eq!(epoch_of_number(&Number::Integer(1_775_253_620_000)), Some(epoch_instant()));
        assert_eq!(epoch_of_number(&Number::Integer(1_775_253_620_000_000_000)), Some(epoch_instant()));
        assert_eq!(epoch_instant().to_string(), "2026-04-03T22:00:20Z");
    }

    #[test]
    fn an_epoch_number_reads_the_same_instant_as_its_text() {
        for (number, text) in [
            (1_775_253_620, "1775253620"),
            (1_775_253_620_250, "1775253620250"),
            (-1_775_253_620, "-1775253620"),
        ] {
            assert_eq!(epoch_of_number(&Number::Integer(number)), epoch_of_text(text), "mismatch for {number}");
        }
    }

    #[test]
    fn a_whole_float_epoch_reads_like_the_integer() {
        assert_eq!(epoch_of_number(&float(1_775_253_620.0)), Some(epoch_instant()));
    }

    #[test]
    fn a_fractional_epoch_keeps_its_fraction_as_a_number_and_as_text() {
        let expected = epoch_instant().checked_add(SignedDuration::from_millis(500)).unwrap();

        assert_eq!(epoch_of_number(&float(1_775_253_620.5)), Some(expected));
        assert_eq!(epoch_of_number(&float(1_775_253_620_500.0)), Some(expected));
        assert_eq!(epoch_of_text("1775253620.5"), Some(expected));
    }

    #[test]
    fn a_number_too_small_for_an_epoch_is_not_an_instant() {
        assert_eq!(epoch_of_number(&Number::Integer(2026)), None);
        assert_eq!(epoch_of_number(&float(2026.5)), None);
        assert_eq!(epoch_of_text("2026.5"), None);
        assert_eq!(epoch_of_text("2023"), None);
    }
}
