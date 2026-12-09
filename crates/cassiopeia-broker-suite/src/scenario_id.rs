//! A scenario's id, such as `A02`, and the family its letter names.

use derive_more::Display;
use serde::Deserialize;
use std::str::FromStr;
use strum::{EnumIter, EnumString};
use thiserror::Error;

/// A family of scenarios: one letter and a theme, as the list of the suite's scenarios gives them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, strum::Display, EnumString, EnumIter)]
pub(crate) enum Family {
    /// Broker releases and context providers.
    A,
    /// Ways of loading the same data.
    B,
    /// Values and attribute kinds.
    C,
    /// Locations.
    D,
    /// Paging, order and limits.
    E,
    /// Selection and tenancy.
    F,
    /// Incremental reads and cursors.
    G,
    /// Load, concurrency and stopping.
    H,
    /// `ngsi-v2 types`.
    I,
    /// `ngsi-v2 scaffold`.
    J,
    /// Writers and the NGSI-LD side.
    K,
    /// Failures, authentication and the network.
    L,
    /// Other commands on broker data.
    M,
}

impl Family {
    /// How many scenarios the family holds once it is built whole, numbered from 1.
    pub(crate) const fn size(self) -> u8 {
        match self {
            Family::A => 16,
            Family::B | Family::L => 12,
            Family::C => 20,
            Family::D | Family::H | Family::K | Family::M => 8,
            Family::E | Family::J => 14,
            Family::F => 15,
            Family::G => 18,
            Family::I => 7,
        }
    }
}

/// A scenario's id: its family's letter and its number in the family, written with two digits.
#[derive(Debug, Display, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
#[display("{family}{number:02}")]
pub(crate) struct ScenarioId {
    family: Family,
    number: u8,
}

impl ScenarioId {
    /// The family the id belongs to.
    pub(crate) const fn family(self) -> Family {
        self.family
    }

    /// The id of the scenario `number` of `family`, when the family holds that many.
    pub(crate) const fn of(family: Family, number: u8) -> Result<ScenarioId, ScenarioIdError> {
        if number == 0 || number > family.size() {
            return Err(ScenarioIdError::OutsideFamily {
                family,
                number,
                size: family.size(),
            });
        }
        Ok(ScenarioId { family, number })
    }
}

/// Why a text is no scenario id.
#[derive(Debug, Error)]
pub(crate) enum ScenarioIdError {
    /// The text does not start with a family's letter followed by two digits.
    #[error("`{text}` is no scenario id, which is a family's letter and two digits, such as `A02`")]
    Shape {
        /// The text read.
        text: String,
    },
    /// The number is not one of the family's.
    #[error("family {family} holds scenarios 1 to {size}, not {number}")]
    OutsideFamily {
        /// The family named.
        family: Family,
        /// The number named.
        number: u8,
        /// How many scenarios the family holds.
        size: u8,
    },
}

impl FromStr for ScenarioId {
    type Err = ScenarioIdError;

    fn from_str(text: &str) -> Result<ScenarioId, ScenarioIdError> {
        let shape = || ScenarioIdError::Shape { text: text.to_owned() };
        let (letter, digits) = text.split_at_checked(1).ok_or_else(shape)?;
        if digits.len() != 2 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(shape());
        }
        let family = Family::from_str(letter).map_err(|_| shape())?;
        let number = digits.parse().map_err(|_| shape())?;
        ScenarioId::of(family, number)
    }
}

impl TryFrom<String> for ScenarioId {
    type Error = ScenarioIdError;

    fn try_from(text: String) -> Result<ScenarioId, ScenarioIdError> {
        ScenarioId::from_str(&text)
    }
}

#[cfg(test)]
mod tests {
    use crate::scenario_id::{Family, ScenarioId};
    use pretty_assertions::assert_eq;
    use std::str::FromStr;
    use strum::IntoEnumIterator;

    #[test]
    fn an_id_is_read_and_written_with_two_digits() {
        let id = ScenarioId::from_str("A02").unwrap();

        assert_eq!((id.family(), id.to_string()), (Family::A, "A02".to_owned()));
    }

    #[test]
    fn an_id_beyond_its_family_or_of_another_shape_is_refused() {
        assert!(ScenarioId::from_str("A17").is_err());
        assert!(ScenarioId::from_str("A00").is_err());
        assert!(ScenarioId::from_str("A2").is_err());
        assert!(ScenarioId::from_str("Z01").is_err());
        assert!(ScenarioId::from_str("").is_err());
    }

    #[test]
    fn the_families_hold_the_160_scenarios_of_the_list() {
        assert_eq!(Family::iter().map(|family| u32::from(family.size())).sum::<u32>(), 160);
    }
}
