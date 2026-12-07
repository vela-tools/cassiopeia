use chrono::{DateTime, Utc};

/// Where a reset leaves the read positions it applies to, whatever the kind of input.
///
/// A reset changes where the next cycle of an incremental read starts: at the input's initial point
/// again, or a lookback behind a chosen instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetTarget {
    /// Removes the positions, so the next cycle starts at the input's `initial` point.
    InitialPoint,
    /// Sets the high-water marks of the positions to the instant and forgets the entities they have
    /// seen.
    HighWater(DateTime<Utc>),
}
