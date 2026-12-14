//! How many successful runs the feedback notices have counted.

use derive_more::Display;
use serde::{Deserialize, Serialize};

/// How many successful runs the feedback notices have counted, kept in the state file as a plain
/// number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize, Display)]
#[serde(transparent)]
pub struct RunCount(usize);

impl RunCount {
    /// A count of `runs` runs.
    #[must_use]
    pub const fn new(runs: usize) -> RunCount {
        RunCount(runs)
    }

    /// The count with one more run, which stops at the largest count instead of wrapping.
    #[must_use]
    pub const fn next(self) -> RunCount {
        RunCount(self.0.saturating_add(1))
    }
}

#[cfg(test)]
mod tests {
    use crate::run_count::RunCount;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_run_count_is_kept_as_a_plain_number() -> serde_json::Result<()> {
        assert_eq!(serde_json::to_string(&RunCount::new(4))?, "4");
        assert_eq!(serde_json::from_str::<RunCount>("4")?, RunCount::new(4));
        Ok(())
    }

    #[test]
    fn the_next_count_is_one_more_and_stops_at_the_largest() {
        assert_eq!(RunCount::new(4).next(), RunCount::new(5));
        assert_eq!(RunCount::new(usize::MAX).next(), RunCount::new(usize::MAX));
    }

    #[test]
    fn a_run_count_reads_as_its_number() {
        assert_eq!(RunCount::new(3).to_string(), "3");
    }
}
