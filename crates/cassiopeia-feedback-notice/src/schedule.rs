//! How often feedback notices may appear.

use chrono::TimeDelta;

/// How many successful runs complete before the first notice may appear, so nobody sees one while
/// they are still trying Cassiopeia out.
pub const FIRST_NOTICE_AFTER_RUNS: usize = 5;

/// The shortest time between two notices: someone who runs Cassiopeia every day sees at most one
/// notice every three weeks.
pub const MINIMUM_INTERVAL: TimeDelta = TimeDelta::days(21);
