//! Which stacks a scenario runs on.

use crate::{broker_traits::TraitRequirements, stack::Stack};
use semver::VersionReq;
use serde::Deserialize;

/// Which stacks a scenario runs on: by the traits that must hold or not, or, only where no trait
/// says it, by the release.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum BrokerSelection {
    /// Each trait named must have the value given: `true` holds, `false` does not.
    Traits(TraitRequirements),
    /// The stack's release must meet the requirement, such as `=1.12.0`.
    Releases(VersionReq),
}

impl BrokerSelection {
    /// Whether the scenario runs on `stack`.
    pub(crate) fn admits(&self, stack: &Stack) -> bool {
        match self {
            BrokerSelection::Traits(requirements) => requirements.met_by(stack.traits()),
            BrokerSelection::Releases(requirement) => requirement.matches(stack.release()),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        broker_selection::BrokerSelection,
        stack::{Stack, StackName},
        suite_folders::SuiteFolders,
    };
    use std::str::FromStr;

    fn stack(name: &str) -> Stack {
        Stack::read(&SuiteFolders::of_crate(), StackName::from_str(name).unwrap()).unwrap()
    }

    #[test]
    fn a_selection_by_traits_admits_the_stacks_whose_traits_have_the_values_given() {
        let older: BrokerSelection = serde_json5::from_str("{ traits: { skipForwarding: false, registrations: true } }").unwrap();

        assert!(older.admits(&stack("orion-2.4.0")));
        assert!(older.admits(&stack("orion-1.13.0")));
        assert!(!older.admits(&stack("orion-1.12.0")));
        assert!(!older.admits(&stack("orion-3.1.0")));
    }

    #[test]
    fn a_selection_by_release_admits_the_releases_that_meet_it() {
        let oldest: BrokerSelection = serde_json5::from_str(r#"{ releases: "=1.12.0" }"#).unwrap();

        assert!(oldest.admits(&stack("orion-1.12.0")));
        assert!(!oldest.admits(&stack("orion-1.13.0")));
    }
}
