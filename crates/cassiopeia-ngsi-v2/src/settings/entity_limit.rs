use derive_more::{Display, Into};
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;
use thiserror::Error;

/// The most entities one cycle of a read collects, at least 1. The default is 500000.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, Into, SmartDefault, Serialize, Deserialize)]
#[serde(try_from = "u64")]
pub struct EntityLimit(#[default(500_000)] u64);

/// Why a number is no entity limit: it is zero.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("`limits.entities` is at least 1, not 0")]
pub struct EntityLimitError;

impl EntityLimit {
    /// The most entities one cycle collects.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl TryFrom<u64> for EntityLimit {
    type Error = EntityLimitError;

    fn try_from(entities: u64) -> Result<EntityLimit, EntityLimitError> {
        match entities {
            0 => Err(EntityLimitError),
            entities => Ok(EntityLimit(entities)),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::settings::entity_limit::{EntityLimit, EntityLimitError};
    use pretty_assertions::assert_eq;

    #[test]
    fn an_entity_limit_defaults_to_half_a_million_entities() {
        assert_eq!(EntityLimit::default().get(), 500_000);
    }

    #[test]
    fn an_entity_limit_of_zero_is_refused_naming_the_value_and_the_range() {
        assert_eq!(EntityLimit::try_from(0), Err(EntityLimitError));
        assert_eq!(
            serde_json::from_str::<EntityLimit>("0").unwrap_err().to_string(),
            "`limits.entities` is at least 1, not 0"
        );
    }

    #[test]
    fn an_entity_limit_of_one_or_more_is_kept() {
        assert_eq!(EntityLimit::try_from(1).map(EntityLimit::get), Ok(1));
        assert_eq!(EntityLimit::try_from(u64::MAX).map(EntityLimit::get), Ok(u64::MAX));
        assert_eq!(serde_json::to_string(&serde_json::from_str::<EntityLimit>("1000").unwrap()).unwrap(), "1000");
        assert_eq!(EntityLimit::try_from(3).unwrap().to_string(), "3");
    }
}
