use humantime::format_duration;
use humantime_serde::Serde;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use thiserror::Error;

/// The longest lookback: seven days.
const MAX_LOOKBACK: Duration = Duration::from_hours(7 * 24);

/// How far behind its high-water mark a read that resumes reads each stream again, written the way
/// `humantime` reads it, such as `1h`, and at most seven days.
///
/// A reading a server stores late carries an earlier time than readings already read, so only a read
/// that reaches back that far finds it. Each input states its own default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "Serde<Duration>")]
pub struct Lookback(#[serde(with = "humantime_serde")] Duration);

/// Why a duration is no lookback.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("`lookback` is at most 7d, not {}", format_duration(*.0))]
pub struct LookbackError(Duration);

impl Lookback {
    /// The lookback of `SECONDS` seconds, for a lookback a program states rather than reads, such as
    /// an input's default. It is checked when the program is built, so a lookback past seven days
    /// fails to build. Called in a const context, such as a `const` item or an inline `const` block,
    /// it is checked by `cargo check` too:
    ///
    /// ```compile_fail
    /// use cassiopeia_time_point::lookback::Lookback;
    ///
    /// let _ = Lookback::from_secs::<{ 8 * 24 * 60 * 60 }>();
    /// ```
    #[must_use]
    pub const fn from_secs<const SECONDS: u64>() -> Lookback {
        const { assert!(SECONDS <= MAX_LOOKBACK.as_secs(), "a lookback is at most seven days") };
        Lookback(Duration::from_secs(SECONDS))
    }

    /// How far behind its high-water mark a stream is read again.
    #[must_use]
    pub const fn get(self) -> Duration {
        self.0
    }
}

impl TryFrom<Duration> for Lookback {
    type Error = LookbackError;

    fn try_from(lookback: Duration) -> Result<Lookback, LookbackError> {
        if lookback > MAX_LOOKBACK {
            return Err(LookbackError(lookback));
        }
        Ok(Lookback(lookback))
    }
}

impl TryFrom<Serde<Duration>> for Lookback {
    type Error = LookbackError;

    fn try_from(lookback: Serde<Duration>) -> Result<Lookback, LookbackError> {
        Lookback::try_from(lookback.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use crate::lookback::{Lookback, LookbackError};
    use pretty_assertions::assert_eq;
    use std::time::Duration;

    #[test]
    fn a_lookback_above_seven_days_is_refused() {
        let refusal = serde_json::from_str::<Lookback>(r#""8d""#).unwrap_err();

        assert!(refusal.to_string().contains("`lookback` is at most 7d, not 8days"), "{refusal}");
        assert_eq!(
            Lookback::try_from(Duration::from_hours(8 * 24)),
            Err(LookbackError(Duration::from_hours(8 * 24)))
        );
    }

    #[test]
    fn a_lookback_of_seven_days_or_less_is_read_and_written_as_humantime_writes_it() {
        for (text, lookback) in [
            (r#""7d""#, Duration::from_hours(7 * 24)),
            (r#""1h""#, Duration::from_hours(1)),
            (r#""0s""#, Duration::ZERO),
        ] {
            assert_eq!(serde_json::from_str::<Lookback>(text).unwrap().get(), lookback, "{text}");
        }
        assert_eq!(
            serde_json::to_string(&Lookback::try_from(Duration::from_mins(30)).unwrap()).unwrap(),
            r#""30m""#
        );
    }

    #[test]
    fn a_lookback_a_program_states_is_kept_up_to_seven_days() {
        assert_eq!(Lookback::from_secs::<3600>().get(), Duration::from_hours(1));
        assert_eq!(Lookback::from_secs::<{ 7 * 24 * 60 * 60 }>().get(), Duration::from_hours(7 * 24));
    }
}
