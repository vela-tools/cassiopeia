//! Which stacks a scenario runs on.

use crate::{
    broker_traits::TraitRequirements,
    stack::{Stack, StackName},
};
use semver::VersionReq;
use serde::Deserialize;
use std::collections::BTreeSet;

/// Which stacks a scenario runs on: by the traits that must hold or not; only where no trait says it,
/// by the release; and only where the release does not tell two stacks apart, as for the two of Orion
/// 4.7.0 that differ in `-reqMutexPolicy`, by the stacks' names.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum BrokerSelection {
    /// Each trait named must have the value given: `true` holds, `false` does not.
    Traits(TraitRequirements),
    /// The stack's release must meet the requirement, such as `=1.12.0`.
    Releases(VersionReq),
    /// The stack must be one of these.
    Stacks(BTreeSet<StackName>),
}

impl BrokerSelection {
    /// Whether the scenario runs on `stack`.
    pub(crate) fn admits(&self, stack: &Stack) -> bool {
        match self {
            BrokerSelection::Traits(requirements) => requirements.met_by(stack.traits()),
            BrokerSelection::Releases(requirement) => requirement.matches(stack.release()),
            BrokerSelection::Stacks(names) => names.contains(stack.name()),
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

    #[test]
    fn a_selection_by_name_tells_apart_two_stacks_of_one_release() {
        let mutex_none: BrokerSelection = serde_json5::from_str(r#"{ stacks: ["orion-4.7.0-mutex-none"] }"#).unwrap();

        assert!(mutex_none.admits(&stack("orion-4.7.0-mutex-none")));
        assert!(!mutex_none.admits(&stack("orion-4.7.0")));
        assert!(serde_json5::from_str::<BrokerSelection>(r#"{ stacks: ["shared"] }"#).is_err());
    }
}
