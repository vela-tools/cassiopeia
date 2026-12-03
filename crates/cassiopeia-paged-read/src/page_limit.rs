use derive_more::Display;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;
use thiserror::Error;

/// The most pages one read follows, at least 1. The default is 1000.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, SmartDefault, Serialize, Deserialize)]
#[serde(try_from = "u64")]
pub struct PageLimit(#[default(1000)] u32);

/// Why a number is no page limit: it is zero, or past what a read can count.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("`limits.pages` is at least 1 and at most 4294967295, not {0}")]
pub struct PageLimitError(u64);

impl PageLimit {
    /// The most pages one read follows.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl TryFrom<u64> for PageLimit {
    type Error = PageLimitError;

    fn try_from(pages: u64) -> Result<PageLimit, PageLimitError> {
        u32::try_from(pages).ok().filter(|pages| *pages > 0).map(PageLimit).ok_or(PageLimitError(pages))
    }
}

#[cfg(test)]
mod tests {
    use crate::page_limit::{PageLimit, PageLimitError};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_page_limit_defaults_to_a_thousand_pages() {
        assert_eq!(PageLimit::default().get(), 1000);
    }

    #[test]
    fn a_page_limit_of_zero_or_past_what_a_read_counts_is_refused() {
        assert_eq!(PageLimit::try_from(0), Err(PageLimitError(0)));
        assert_eq!(PageLimit::try_from(5_000_000_000), Err(PageLimitError(5_000_000_000)));
        assert_eq!(
            serde_json::from_str::<PageLimit>("0").unwrap_err().to_string(),
            "`limits.pages` is at least 1 and at most 4294967295, not 0"
        );
    }

    #[test]
    fn a_page_limit_up_to_what_a_read_counts_is_kept() {
        assert_eq!(PageLimit::try_from(1).map(PageLimit::get), Ok(1));
        assert_eq!(PageLimit::try_from(4_294_967_295).map(PageLimit::get), Ok(u32::MAX));
        assert_eq!(serde_json::to_string(&serde_json::from_str::<PageLimit>("10").unwrap()).unwrap(), "10");
    }
}
