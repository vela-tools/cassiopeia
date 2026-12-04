use cassiopeia_time_point::instant_text::instant_text;
use chrono::{DateTime, ParseError, Utc};
use derive_more::Display;

/// An instant a read sends a broker, with the text it is written as: one the broker served, written
/// as the broker wrote it, or one the read states itself, such as the start of an incremental read's
/// range, written as [`instant_text`] writes it.
///
/// A broker writes a `DateTime` in UTC with a fraction of a second, but two texts can name one
/// instant, such as `2026-11-02T08:00:01.000Z` and `2026-11-02T08:00:01.00Z`. So a read compares two
/// broker instants by [`BrokerInstant::instant`], and sends one back to the broker as
/// [`BrokerInstant::text`], so nothing is lost to rewriting it. Two broker instants are equal only
/// when their texts are too.
#[derive(Debug, Clone, PartialEq, Eq, Display)]
#[display("{text}")]
pub struct BrokerInstant {
    /// The instant.
    instant: DateTime<Utc>,
    /// The text it is written as: the broker's, or [`instant_text`]'s for an instant the read
    /// states.
    text: Box<str>,
}

impl BrokerInstant {
    /// `instant` as the read writes it itself, as it does the start of the range an incremental read
    /// asks for. Its text is the one [`instant_text`] writes, not one a broker wrote.
    #[must_use]
    pub fn stated(instant: DateTime<Utc>) -> BrokerInstant {
        BrokerInstant {
            instant,
            text: instant_text(instant).into(),
        }
    }

    /// The instant, to compare with another.
    #[must_use]
    pub const fn instant(&self) -> DateTime<Utc> {
        self.instant
    }

    /// The text the instant is written as: the broker's, or [`instant_text`]'s for an instant the
    /// read states.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }
}

impl TryFrom<&str> for BrokerInstant {
    type Error = ParseError;

    /// Reads `text` as an RFC 3339 instant, which every `DateTime` a broker serves is.
    fn try_from(text: &str) -> Result<BrokerInstant, ParseError> {
        Ok(BrokerInstant {
            instant: DateTime::parse_from_rfc3339(text)?.to_utc(),
            text: text.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::broker_instant::BrokerInstant;
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_broker_instant_keeps_the_text_it_was_written_as() {
        let instant = BrokerInstant::try_from("2026-11-02T08:00:01.00Z").unwrap();

        assert_eq!(instant.text(), "2026-11-02T08:00:01.00Z");
        assert_eq!(instant.to_string(), "2026-11-02T08:00:01.00Z");
        assert_eq!(instant.instant(), Utc.with_ymd_and_hms(2026, 11, 2, 8, 0, 1).unwrap());
    }

    #[test]
    fn two_texts_of_one_instant_name_the_same_instant() {
        let three_digits = BrokerInstant::try_from("2026-11-02T08:00:01.000Z").unwrap();
        let two_digits = BrokerInstant::try_from("2026-11-02T08:00:01.00Z").unwrap();

        assert_eq!(three_digits.instant(), two_digits.instant());
        assert!(three_digits != two_digits, "their texts differ");
    }

    #[test]
    fn an_instant_the_read_states_is_written_as_every_instant_a_read_writes() {
        let stated = BrokerInstant::stated(Utc.with_ymd_and_hms(2026, 12, 2, 9, 57, 10).unwrap());

        assert_eq!(stated.text(), "2026-12-02T09:57:10Z");
        assert_eq!(stated.instant(), Utc.with_ymd_and_hms(2026, 12, 2, 9, 57, 10).unwrap());
    }

    #[test]
    fn a_text_that_is_no_instant_is_refused() {
        for text in ["yesterday", "", "2026-11-02", "2026-11-02T08:00:01"] {
            assert!(BrokerInstant::try_from(text).is_err(), "{text}");
        }
    }
}
