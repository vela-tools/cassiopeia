//! Whether the user wants feedback notices at all.

use serde::{Deserialize, Serialize};
use strum::{Display, EnumString};

/// Whether the user wants feedback notices at all.
///
/// `cassiopeia feedback off` records [`Preference::Disabled`] and `cassiopeia feedback on` records
/// [`Preference::Enabled`]. The same two words switch notices off through the environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Display, EnumString)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
pub enum Preference {
    /// Notices may appear, as often as the schedule allows.
    #[default]
    Enabled,
    /// Notices never appear.
    Disabled,
}

#[cfg(test)]
mod tests {
    use crate::preference::Preference;
    use pretty_assertions::assert_eq;
    use std::str::FromStr;

    #[test]
    fn notices_are_enabled_until_turned_off() {
        assert_eq!(Preference::default(), Preference::Enabled);
    }

    #[test]
    fn a_preference_is_written_and_read_as_a_kebab_case_word() {
        assert_eq!(Preference::Disabled.to_string(), "disabled");
        assert_eq!(Preference::from_str("disabled"), Ok(Preference::Disabled));
        assert_eq!(Preference::from_str("enabled"), Ok(Preference::Enabled));
    }

    #[test]
    fn a_preference_is_serialised_as_a_kebab_case_word() -> serde_json::Result<()> {
        assert_eq!(serde_json::to_string(&Preference::Disabled)?, "\"disabled\"");
        assert_eq!(serde_json::from_str::<Preference>("\"enabled\"")?, Preference::Enabled);
        Ok(())
    }
}
