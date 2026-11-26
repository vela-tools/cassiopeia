use derive_more::Display;
use serde::{Deserialize, Serialize};
use std::num::NonZeroUsize;

/// Where an item stands among the items an entity template's `each` gave for one record, counted
/// from 1, as diagnostics name it: the second item of `models` is `models[2]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Display, Serialize, Deserialize)]
#[display("{_0}")]
#[serde(transparent)]
pub struct ItemPosition(NonZeroUsize);

impl ItemPosition {
    /// The position of the item at the zero-based `index`.
    #[must_use]
    pub const fn of_index(index: usize) -> ItemPosition {
        ItemPosition(NonZeroUsize::MIN.saturating_add(index))
    }
}

#[cfg(test)]
mod tests {
    use crate::template::item_position::ItemPosition;
    use pretty_assertions::assert_eq;

    #[test]
    fn an_item_is_counted_from_one() {
        assert_eq!(ItemPosition::of_index(0).to_string(), "1");
        assert_eq!(ItemPosition::of_index(1).to_string(), "2");
    }
}
