//! How many feedback notices have been shown.

use derive_more::Display;
use serde::{Deserialize, Serialize};

/// How many feedback notices have been shown, kept in the state file as a plain number. It picks the
/// message and trailer of the next notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize, Display)]
#[serde(transparent)]
pub struct NoticeCount(usize);

impl NoticeCount {
    /// A count of `shown` notices.
    #[must_use]
    pub const fn new(shown: usize) -> NoticeCount {
        NoticeCount(shown)
    }

    /// The count with one more notice, which stops at the largest count instead of wrapping.
    #[must_use]
    pub const fn next(self) -> NoticeCount {
        NoticeCount(self.0.saturating_add(1))
    }

    /// The number of notices shown, such as to pick an entry of a list walked in a loop.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::notice_count::NoticeCount;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_notice_count_is_kept_as_a_plain_number() -> serde_json::Result<()> {
        assert_eq!(serde_json::to_string(&NoticeCount::new(2))?, "2");
        assert_eq!(serde_json::from_str::<NoticeCount>("2")?, NoticeCount::new(2));
        Ok(())
    }

    #[test]
    fn the_next_count_is_one_more_and_stops_at_the_largest() {
        assert_eq!(NoticeCount::new(1).next().get(), 2);
        assert_eq!(NoticeCount::new(usize::MAX).next().get(), usize::MAX);
    }

    #[test]
    fn a_notice_count_reads_as_its_number() {
        assert_eq!(NoticeCount::new(7).to_string(), "7");
    }
}
