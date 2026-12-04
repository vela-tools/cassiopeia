use cassiopeia_paged_read::page_limit::PageLimit;
use derive_more::{Display, Into};
use getset::CopyGetters;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;
use thiserror::Error;

/// How far one cycle of a read goes: the most pages a traversal follows and the most Observations
/// the cycle collects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, CopyGetters)]
#[serde(deny_unknown_fields)]
#[getset(get_copy = "pub")]
pub struct CollectLimits {
    /// The most pages one traversal follows.
    #[serde(default)]
    pages: PageLimit,
    /// The most Observations one cycle collects.
    #[serde(default)]
    observations: ObservationLimit,
}

/// The most Observations one cycle collects, at least 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, Into, SmartDefault, Serialize, Deserialize)]
#[serde(try_from = "u64")]
pub struct ObservationLimit(#[default(500_000)] u64);

/// Why a number is no Observation limit: it is zero.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("`limits.observations` is at least 1, not 0")]
pub struct ObservationLimitError;

impl ObservationLimit {
    /// The most Observations one cycle collects.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl TryFrom<u64> for ObservationLimit {
    type Error = ObservationLimitError;

    fn try_from(observations: u64) -> Result<ObservationLimit, ObservationLimitError> {
        match observations {
            0 => Err(ObservationLimitError),
            observations => Ok(ObservationLimit(observations)),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::settings::collect_limits::{CollectLimits, ObservationLimit, ObservationLimitError};
    use pretty_assertions::assert_eq;

    #[test]
    fn limits_default_to_a_thousand_pages_and_half_a_million_observations() {
        let limits = CollectLimits::default();

        assert_eq!(limits.pages().get(), 1000);
        assert_eq!(limits.observations().get(), 500_000);
    }

    #[test]
    fn a_limit_of_zero_is_refused() {
        assert_eq!(ObservationLimit::try_from(0), Err(ObservationLimitError));

        let error = serde_json::from_str::<CollectLimits>(r#"{"pages": 0}"#).unwrap_err();

        assert!(
            error.to_string().contains("`limits.pages` is at least 1 and at most 4294967295, not 0"),
            "{error}"
        );
    }

    #[test]
    fn a_stated_limit_keeps_the_other_at_its_default() {
        let limits: CollectLimits = serde_json::from_str(r#"{"pages": 10}"#).unwrap();

        assert_eq!(limits.pages().get(), 10);
        assert_eq!(limits.observations().get(), 500_000);
    }

    #[test]
    fn an_unknown_limit_is_refused() {
        assert!(serde_json::from_str::<CollectLimits>(r#"{"requests": 10}"#).is_err());
    }
}
