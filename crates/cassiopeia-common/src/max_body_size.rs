use derive_more::Display;
use smart_default::SmartDefault;
use std::{num::NonZeroU64, str::FromStr};
use strum::EnumString;
use thiserror::Error;

/// The unit a size is written in, each 1024 times the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, strum::Display, EnumString)]
pub enum SizeUnit {
    /// One byte.
    B,
    /// 1024 bytes.
    KiB,
    /// 1024 kibibytes.
    MiB,
    /// 1024 mebibytes.
    GiB,
    /// 1024 gibibytes.
    TiB,
}

impl SizeUnit {
    /// How many bytes one of this unit holds.
    #[must_use]
    pub const fn bytes(self) -> u64 {
        match self {
            SizeUnit::B => 1,
            SizeUnit::KiB => 1 << 10,
            SizeUnit::MiB => 1 << 20,
            SizeUnit::GiB => 1 << 30,
            SizeUnit::TiB => 1 << 40,
        }
    }
}

/// The most bytes one response body may hold, written as a size: a whole number above zero followed
/// by a unit, with no space between them, such as `512MiB` or `8GiB`.
///
/// The maximum is per response, so the bodies of a read's several requests are not added together.
/// It shows itself as it was written, so a message names the maximum the way the manifest states it.
/// The default is `4GiB`, 4294967296 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Display, SmartDefault)]
#[display("{count}{unit}")]
pub struct MaxBodySize {
    /// How many units the size holds.
    #[default(NonZeroU64::MIN.saturating_add(3))]
    count: NonZeroU64,
    /// The unit the size is written in.
    #[default(SizeUnit::GiB)]
    unit: SizeUnit,
}

/// Why a text is no size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum MaxBodySizeError {
    /// The text is not a whole number above zero followed by one of the units.
    #[error("a size is a text of a whole number above zero followed by `B`, `KiB`, `MiB`, `GiB` or `TiB`, with no space between them, such as \"512MiB\"")]
    Form,
    /// The size holds more bytes than a count of bytes can.
    #[error("a size holds at most {} bytes", u64::MAX)]
    TooLarge,
}

impl MaxBodySize {
    /// How many bytes the size holds.
    #[must_use]
    pub const fn bytes(self) -> u64 {
        // A size is only built when its bytes fit, so the product never saturates.
        self.count.get().saturating_mul(self.unit.bytes())
    }
}

impl FromStr for MaxBodySize {
    type Err = MaxBodySizeError;

    /// Reads a size as a manifest writes it: digits, then one of the units, and nothing else, so
    /// neither a space, a sign, a fraction nor a unit of 1000 bytes such as `MB` reads as one.
    fn from_str(text: &str) -> Result<MaxBodySize, MaxBodySizeError> {
        let (digits, unit) = text.split_at(text.find(|character: char| !character.is_ascii_digit()).unwrap_or(text.len()));
        let unit = SizeUnit::from_str(unit).map_err(|_| MaxBodySizeError::Form)?;
        if digits.is_empty() {
            return Err(MaxBodySizeError::Form);
        }
        // The digits are ASCII digits, so the only number they fail to read as is one past `u64`.
        let count = digits.parse::<u64>().map_err(|_| MaxBodySizeError::TooLarge)?;
        let count = NonZeroU64::new(count).ok_or(MaxBodySizeError::Form)?;
        count.get().checked_mul(unit.bytes()).ok_or(MaxBodySizeError::TooLarge)?;
        Ok(MaxBodySize { count, unit })
    }
}

#[cfg(test)]
mod tests {
    use crate::max_body_size::{MaxBodySize, MaxBodySizeError};
    use pretty_assertions::assert_eq;
    use std::str::FromStr;

    #[test]
    fn each_unit_is_1024_times_the_one_before() {
        for (text, bytes) in [
            ("1B", 1),
            ("1KiB", 1024),
            ("512MiB", 512 * 1024 * 1024),
            ("8GiB", 8 * 1024 * 1024 * 1024),
            ("1TiB", 1024 * 1024 * 1024 * 1024),
        ] {
            assert_eq!(MaxBodySize::from_str(text).unwrap().bytes(), bytes, "{text}");
        }
    }

    #[test]
    fn the_default_is_four_gibibytes() {
        assert_eq!(MaxBodySize::default().bytes(), 4_294_967_296);
        assert_eq!(MaxBodySize::default().to_string(), "4GiB");
    }

    #[test]
    fn a_size_shows_itself_as_it_was_written() {
        for text in ["1KiB", "1024B", "8GiB", "1TiB"] {
            assert_eq!(MaxBodySize::from_str(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn a_text_that_is_no_whole_number_above_zero_followed_by_a_unit_is_refused_for_its_form() {
        for text in [
            "0B", "1024", "1.5GiB", "10MB", "8 GiB", " 8GiB", "8GiB ", "+8GiB", "-1KiB", "GiB", "", "8gib", "8KB", "1PiB",
        ] {
            assert_eq!(MaxBodySize::from_str(text), Err(MaxBodySizeError::Form), "{text:?}");
        }
    }

    #[test]
    fn a_size_of_more_bytes_than_a_count_can_hold_is_refused_as_too_large() {
        for text in ["16777216TiB", "18446744073709551616B", "99999999999999999999999KiB"] {
            assert_eq!(MaxBodySize::from_str(text), Err(MaxBodySizeError::TooLarge), "{text}");
        }
        assert_eq!(MaxBodySize::from_str("16777215TiB").unwrap().bytes(), 16_777_215 << 40);
        assert_eq!(MaxBodySize::from_str("18446744073709551615B").unwrap().bytes(), u64::MAX);
    }

    #[test]
    fn a_refusal_names_the_form_a_size_takes() {
        assert_eq!(
            MaxBodySizeError::Form.to_string(),
            "a size is a text of a whole number above zero followed by `B`, `KiB`, `MiB`, `GiB` or `TiB`, with no space between them, such as \"512MiB\""
        );
        assert_eq!(MaxBodySizeError::TooLarge.to_string(), "a size holds at most 18446744073709551615 bytes");
    }
}
