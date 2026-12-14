//! How often feedback notices may appear.

use crate::run_count::RunCount;
use chrono::TimeDelta;

/// How many successful runs complete before the first notice may appear, so nobody sees one while
/// they are still trying Cassiopeia out.
pub const FIRST_NOTICE_AFTER_RUNS: RunCount = RunCount::new(5);

/// The shortest time between two notices: someone who runs Cassiopeia every day sees at most one
/// notice every three weeks.
pub const MINIMUM_INTERVAL: TimeDelta = TimeDelta::days(21);

#[cfg(test)]
mod tests {
    use crate::{
        run_count::RunCount,
        schedule::{FIRST_NOTICE_AFTER_RUNS, MINIMUM_INTERVAL},
    };
    use chrono::TimeDelta;
    use pretty_assertions::assert_eq;

    #[test]
    fn the_first_notice_waits_for_five_runs() {
        assert_eq!(FIRST_NOTICE_AFTER_RUNS, RunCount::new(5));
    }

    #[test]
    fn notices_are_at_least_three_weeks_apart() {
        assert_eq!(MINIMUM_INTERVAL, TimeDelta::weeks(3));
    }
}
