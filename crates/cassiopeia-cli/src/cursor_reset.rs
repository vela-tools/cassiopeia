use crate::error::{CliError, Result};
use cassiopeia_cursor_store::reset_target::ResetTarget;
use cassiopeia_time_point::time_point::TimePoint;
use chrono::{DateTime, Utc};

/// Where a cursor reset at `now` leaves the positions it applies to, whatever the kind of input:
/// removed without `to`, or with their high-water marks at the instant `to` names.
///
/// A high-water mark after now would make the next cycles skip everything before it, so a target
/// after now is refused.
///
/// # Errors
///
/// Returns [`CliError::ResetTargetAfterNow`] when `to` names an instant after `now`.
pub(crate) fn reset_target(to: Option<TimePoint>, now: DateTime<Utc>) -> Result<ResetTarget> {
    let Some(point) = to else {
        return Ok(ResetTarget::InitialPoint);
    };
    let high_water = point.at(now);
    if high_water > now {
        return Err(CliError::ResetTargetAfterNow { to: point });
    }
    Ok(ResetTarget::HighWater(high_water))
}

#[cfg(test)]
mod tests {
    use crate::{
        cursor_reset::reset_target,
        test_cursors::{at, refusal},
    };
    use cassiopeia_cursor_store::reset_target::ResetTarget;
    use cassiopeia_time_point::time_point::TimePoint;
    use pretty_assertions::assert_eq;
    use std::time::Duration;

    #[test]
    fn a_reset_without_a_target_returns_to_the_initial_point() {
        assert_eq!(reset_target(None, at("10:00")).unwrap(), ResetTarget::InitialPoint);
    }

    #[test]
    fn a_reset_target_is_an_instant_or_a_span_before_now() {
        assert_eq!(
            reset_target(Some(TimePoint::Before(Duration::from_hours(1))), at("10:00")).unwrap(),
            ResetTarget::HighWater(at("09:00"))
        );
        assert_eq!(
            reset_target(Some(TimePoint::Instant(at("10:00"))), at("10:00")).unwrap(),
            ResetTarget::HighWater(at("10:00"))
        );
    }

    #[test]
    fn a_reset_target_after_now_is_refused() {
        assert_eq!(
            refusal(reset_target(Some(TimePoint::Instant(at("10:01"))), at("10:00"))),
            "`--to 2026-11-12T10:01:00Z` is after now, and a cursor reset to it would skip everything before it"
        );
    }
}
