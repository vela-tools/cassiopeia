use crate::time_point::{TimePoint, TimePointError};
use chrono::{DateTime, Utc};
use derive_more::Display;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use thiserror::Error;

/// Where a read that resumes starts a stream it has no position for: an instant, or a span longer
/// than zero before the cycle start.
///
/// Written as a [`TimePoint`] is, such as `2026-01-01T00:00:00Z` or `7d`. Each input states its own
/// default, or none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct InitialPoint(TimePoint);

/// Why a text is no initial point.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum InitialPointError {
    /// The text is no point in time.
    #[error("`initial` is {0}")]
    Unreadable(#[from] TimePointError),

    /// The text is a span of zero.
    #[error("`initial` is a span longer than zero, not 0s")]
    Empty,
}

impl InitialPoint {
    /// The point `SECONDS` seconds before the cycle start, for a point a program states rather than
    /// reads, such as an input's default. It is checked when the program is built, so a span of zero
    /// fails to build:
    ///
    /// ```compile_fail
    /// use cassiopeia_time_point::initial_point::InitialPoint;
    ///
    /// let _ = InitialPoint::before_secs::<0>();
    /// ```
    #[must_use]
    pub const fn before_secs<const SECONDS: u64>() -> InitialPoint {
        const { assert!(SECONDS > 0, "an initial point is a span longer than zero") };
        InitialPoint(TimePoint::Before(Duration::from_secs(SECONDS)))
    }

    /// The instant this point names in the cycle that started at `cycle_start`, or the earliest
    /// instant there is when a span reaches back further.
    #[must_use]
    pub fn at(self, cycle_start: DateTime<Utc>) -> DateTime<Utc> {
        self.0.at(cycle_start)
    }
}

impl TryFrom<String> for InitialPoint {
    type Error = InitialPointError;

    fn try_from(text: String) -> Result<InitialPoint, InitialPointError> {
        let point: TimePoint = text.parse()?;
        if point == TimePoint::Before(Duration::ZERO) {
            return Err(InitialPointError::Empty);
        }
        Ok(InitialPoint(point))
    }
}

// Not derivable: a point is written in the notation of its form, which `Display` writes.
impl From<InitialPoint> for String {
    fn from(point: InitialPoint) -> String {
        point.to_string()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        initial_point::{InitialPoint, InitialPointError},
        time_point::TimePoint,
    };
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;
    use std::time::Duration;

    fn instant(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().to_utc()
    }

    fn point(text: &str) -> InitialPoint {
        serde_json::from_str(&format!(r#""{text}""#)).unwrap()
    }

    /// The start of the cycle every test reads in, 2026-11-12T10:00:00Z.
    fn cycle_start() -> DateTime<Utc> {
        instant("2026-11-12T10:00:00Z")
    }

    #[test]
    fn an_rfc_3339_initial_point_is_an_instant_and_any_other_a_duration() {
        let instant_point = point("2026-01-01T00:00:00Z");
        let span = point("7d");

        assert_eq!(instant_point, InitialPoint(TimePoint::Instant(instant("2026-01-01T00:00:00Z"))));
        assert_eq!(instant_point.at(cycle_start()), instant("2026-01-01T00:00:00Z"));
        assert_eq!(span, InitialPoint(TimePoint::Before(Duration::from_hours(7 * 24))));
        assert_eq!(span.at(cycle_start()), instant("2026-11-05T10:00:00Z"));
    }

    #[test]
    fn an_unreadable_or_empty_initial_point_is_refused() {
        for (text, refusal) in [
            ("soon", InitialPointError::Unreadable("soon".parse::<TimePoint>().unwrap_err())),
            ("2026-01-01", InitialPointError::Unreadable("2026-01-01".parse::<TimePoint>().unwrap_err())),
            ("0s", InitialPointError::Empty),
        ] {
            assert_eq!(InitialPoint::try_from(text.to_owned()), Err(refusal), "{text}");
        }
        assert_eq!(
            InitialPoint::try_from("soon".to_owned()).unwrap_err().to_string(),
            "`initial` is an RFC 3339 instant or a span such as `24h`, not `soon`"
        );
    }

    #[test]
    fn an_initial_point_is_written_in_the_notation_it_is_read_in() {
        for text in ["2026-01-01T00:00:00Z", "1day"] {
            assert_eq!(serde_json::to_string(&point(text)).unwrap(), format!(r#""{text}""#));
        }
    }

    #[test]
    fn a_point_a_program_states_is_that_span_before_the_cycle_start() {
        assert_eq!(InitialPoint::before_secs::<{ 24 * 60 * 60 }>(), point("24h"));
    }
}
