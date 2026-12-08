use derive_more::Display;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;
use thiserror::Error;

/// The most entities a broker serves in one page.
const MAX_PAGE_SIZE: u16 = 1000;

/// The `limit` of every request a read of a broker sends: how many entities it asks for in one page,
/// 1 to 1000.
///
/// A broker serves at most 1000 entities in one page and answers a larger `limit` with `400`, so the
/// default asks for its maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, SmartDefault, Serialize, Deserialize)]
#[serde(try_from = "u64")]
pub struct PageSize(#[default(1000)] u16);

/// Why a number is no page size.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("`pageSize` is 1 to 1000, not {0}")]
pub struct PageSizeError(u64);

impl PageSize {
    /// The page size `SIZE`, checked when the program is built: a size outside 1 to 1000 does not
    /// compile.
    #[must_use]
    pub const fn of<const SIZE: u16>() -> PageSize {
        const { assert!(SIZE != 0 && SIZE <= MAX_PAGE_SIZE, "a page size is 1 to 1000") };
        PageSize(SIZE)
    }

    /// The number of entities a page is asked for.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl TryFrom<u64> for PageSize {
    type Error = PageSizeError;

    fn try_from(size: u64) -> Result<PageSize, PageSizeError> {
        u16::try_from(size)
            .ok()
            .filter(|size| (1..=MAX_PAGE_SIZE).contains(size))
            .map(PageSize)
            .ok_or(PageSizeError(size))
    }
}

#[cfg(test)]
mod tests {
    use crate::settings::page_size::{PageSize, PageSizeError};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_page_size_is_one_to_a_thousand() {
        assert_eq!(PageSize::try_from(1).unwrap().get(), 1);
        assert_eq!(PageSize::try_from(1000).unwrap().get(), 1000);
        assert_eq!(PageSize::try_from(0), Err(PageSizeError(0)));
        assert_eq!(PageSize::try_from(1001), Err(PageSizeError(1001)));
        assert_eq!(PageSize::try_from(70_000), Err(PageSizeError(70_000)));
    }

    #[test]
    fn a_page_size_known_when_the_program_is_built_is_the_one_read() {
        assert_eq!(PageSize::of::<100>(), PageSize::try_from(100).unwrap());
        assert_eq!(PageSize::of::<1>().get(), 1);
        assert_eq!(PageSize::of::<1000>().get(), 1000);
    }

    #[test]
    fn a_refused_page_size_names_the_value_and_the_range() {
        assert_eq!(PageSize::try_from(1001).unwrap_err().to_string(), "`pageSize` is 1 to 1000, not 1001");
    }

    #[test]
    fn the_default_page_size_is_the_brokers_maximum() {
        assert_eq!(PageSize::default().get(), 1000);
    }

    #[test]
    fn a_page_size_is_written_as_its_number() {
        assert_eq!(serde_json::to_string(&PageSize::try_from(200).unwrap()).unwrap(), "200");
        assert_eq!(serde_json::from_str::<PageSize>("200").unwrap().get(), 200);
    }
}
