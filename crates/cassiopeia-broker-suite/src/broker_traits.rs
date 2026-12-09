//! What a broker release does differently, in one place.
//!
//! Each trait is a difference the source-format guide or Orion's own sources name, and holds for a
//! range of releases. A scenario names traits, never release numbers, where its expectation depends
//! on them.

use crate::stack::MongoDbVersion;
use semver::Version;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    str::FromStr,
};
use strum::{EnumIter, EnumString, IntoEnumIterator, ParseError};

/// A difference between broker releases a scenario can depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, strum::Display, EnumString, EnumIter)]
#[serde(rename_all = "camelCase")]
#[strum(serialize_all = "camelCase")]
pub(crate) enum TraitName {
    /// The broker lists its registrations, `GET /v2/registrations`: Orion 1.13.0 and later.
    Registrations,
    /// The broker knows `options=skipForwarding`: Orion 3.1.0 and later.
    SkipForwarding,
    /// The broker keeps times in milliseconds: Orion 2.5.0 and later.
    Milliseconds,
    /// The broker serves a builtin's key twice when a user's attribute has its name: before Orion
    /// 2.0.0.
    RepeatedBuiltinKey,
    /// `dateExpires` is a builtin: Orion 1.15.0 and later.
    DateExpiresBuiltin,
    /// The broker serves the `servicePath` builtin: Orion 3.11.0 and later.
    ServicePath,
    /// The broker lists `dateExpires` among a type's attributes in `GET /v2/types`: Orion 1.15.0
    /// to 3.10.1, until Orion's change 1feb7f2d5, first released in 3.11.0.
    ListsDateExpires,
    /// The broker accepts `NGSIv1`, `POST /v1/updateContext`: before Orion 4.0.0, which removed its
    /// routes with Orion's pull request #4563, in neither 3.11.0 nor 3.12.0.
    Ngsiv1,
    /// The broker knows `options=upsert` on `POST /v2/entities`: Orion 1.15.0 and later.
    UpsertOption,
    /// A registration must carry `legacyForwarding: true`, since the broker forwards only `NGSIv1`:
    /// until Orion 2.2.0, whose `postRegistration` still refuses one without it.
    LegacyForwarding,
    /// The broker reads a batch's `actionType` as NGSI-v2 spells it, such as `appendStrict`: Orion
    /// 1.14.0 and later, since Orion's change 4e832b4ab. An older one reads only the `NGSIv1` forms,
    /// such as `APPEND_STRICT`.
    CamelCaseActionType,
    /// The broker answers a query its database refuses, such as an `idPattern` MongoDB cannot
    /// compile, with `500`: Orion 3.0.0, on the driver it took then, to 4.2.0. Orion's change
    /// 4125c4d40, first released in 4.3.0, drops the error, and the query is answered `200` with no
    /// entity, as an `idPattern` MongoDB cannot compile is before 3.0.0.
    DatabaseErrorAnswered,
    /// The broker, told to stop, answers the page a read has in flight `200` with no entity: Orion
    /// 4.3.0 and later. A stopping Orion takes its database connections out of use while it still
    /// accepts requests, and Orion's change 4125c4d40 drops the error of a query made without one,
    /// as it drops any database error. Orion 3.0.0 to 4.2.0 answers that query `500`, and an older
    /// one does not answer it.
    StopAnsweredEmpty,
    /// The broker can serve one request's dates to another it answers at the same moment: before
    /// Orion 2.5.0. `isodate2str` (`src/lib/common/string.cpp`) renders every date Orion serves,
    /// builtins and `DateTime` values alike, through `gmtime()`, whose one `struct tm` every thread
    /// shares, as its comment says: "FIXME P6: change implementation to use `gmtime_r`". Orion's
    /// change b773b51d5, "FIX `gmtime()` -> `gmtime_r()`", first released in 2.5.0, gives each its own.
    RacyDates,
    /// The stack's MongoDB is 6.0 or later, which spills a large sort to disk instead of refusing
    /// it: the MongoDB of Orion 3.11.0 and later.
    Mongo6,
}

impl TraitName {
    /// Whether the trait holds for a broker of `release` beside a MongoDB of `mongodb`.
    fn holds_for(self, release: &Version, mongodb: MongoDbVersion) -> bool {
        let from = |major, minor| *release >= Version::new(major, minor, 0);
        match self {
            TraitName::Registrations => from(1, 13),
            TraitName::SkipForwarding => from(3, 1),
            TraitName::Milliseconds => from(2, 5),
            TraitName::RepeatedBuiltinKey => !from(2, 0),
            TraitName::DateExpiresBuiltin | TraitName::UpsertOption => from(1, 15),
            TraitName::ServicePath => from(3, 11),
            TraitName::ListsDateExpires => from(1, 15) && !from(3, 11),
            TraitName::Ngsiv1 => !from(4, 0),
            TraitName::LegacyForwarding => !from(2, 3),
            TraitName::CamelCaseActionType => from(1, 14),
            TraitName::DatabaseErrorAnswered => from(3, 0) && !from(4, 3),
            TraitName::StopAnsweredEmpty => from(4, 3),
            TraitName::RacyDates => !from(2, 5),
            TraitName::Mongo6 => mongodb.major() >= 6,
        }
    }
}

/// The traits that hold for one stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BrokerTraits {
    held: BTreeSet<TraitName>,
}

impl BrokerTraits {
    /// The traits of a broker of `release` beside a MongoDB of `mongodb`.
    pub(crate) fn of(release: &Version, mongodb: MongoDbVersion) -> BrokerTraits {
        BrokerTraits {
            held: TraitName::iter().filter(|name| name.holds_for(release, mongodb)).collect(),
        }
    }

    /// Whether `name` holds.
    pub(crate) fn holds(&self, name: TraitName) -> bool {
        self.held.contains(&name)
    }

    /// The suffix of a snapshot kept apart by the values of `names`, such as `servicePath-false`, or
    /// `None` when the scenario keeps one snapshot for every stack.
    pub(crate) fn snapshot_suffix(&self, names: &[TraitName]) -> Option<String> {
        (!names.is_empty()).then(|| names.iter().map(|&name| format!("{name}-{}", self.holds(name))).collect::<Vec<_>>().join("_"))
    }
}

/// Traits that must hold, `true`, or must not, `false`. Read from a map whose keys are texts, since
/// `serde_json5` reads no enum as a map's key.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "BTreeMap<String, bool>")]
pub(crate) struct TraitRequirements(BTreeMap<TraitName, bool>);

impl TryFrom<BTreeMap<String, bool>> for TraitRequirements {
    type Error = ParseError;

    fn try_from(texts: BTreeMap<String, bool>) -> Result<TraitRequirements, ParseError> {
        texts
            .into_iter()
            .map(|(name, holds)| TraitName::from_str(&name).map(|name| (name, holds)))
            .collect::<Result<_, _>>()
            .map(TraitRequirements)
    }
}

impl TraitRequirements {
    /// Whether every requirement is met by `traits`.
    pub(crate) fn met_by(&self, traits: &BrokerTraits) -> bool {
        self.0.iter().all(|(&name, &holds)| traits.holds(name) == holds)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        broker_traits::{BrokerTraits, TraitName},
        stack::MongoDbVersion,
    };
    use pretty_assertions::assert_eq;
    use semver::Version;
    use std::str::FromStr;

    fn traits(release: &str, mongodb: &str) -> BrokerTraits {
        BrokerTraits::of(&Version::parse(release).unwrap(), MongoDbVersion::from_str(mongodb).unwrap())
    }

    #[test]
    fn orion_2_4_0_lists_registrations_and_keeps_seconds_without_skip_forwarding() {
        let traits = traits("2.4.0", "3.6");

        assert!(traits.holds(TraitName::Registrations));
        assert!(traits.holds(TraitName::ListsDateExpires));
        assert!(!traits.holds(TraitName::SkipForwarding));
        assert!(!traits.holds(TraitName::Milliseconds));
        assert!(!traits.holds(TraitName::ServicePath));
        assert!(!traits.holds(TraitName::LegacyForwarding));
        assert!(!traits.holds(TraitName::Mongo6));
    }

    #[test]
    fn orion_4_7_0_has_every_later_trait_and_no_ngsiv1() {
        let traits = traits("4.7.0", "8.0");

        assert!(traits.holds(TraitName::SkipForwarding));
        assert!(traits.holds(TraitName::ServicePath));
        assert!(traits.holds(TraitName::Mongo6));
        assert!(!traits.holds(TraitName::ListsDateExpires));
        assert!(!traits.holds(TraitName::Ngsiv1));
    }

    #[test]
    fn ngsiv1_is_accepted_by_orion_3_11_0_and_not_by_4_0_0() {
        assert!(traits("3.11.0", "6.0").holds(TraitName::Ngsiv1));
        assert!(!traits("4.0.0", "6.0").holds(TraitName::Ngsiv1));
    }

    #[test]
    fn a_batch_action_type_is_read_in_camel_case_from_orion_1_14_0() {
        assert!(!traits("1.13.0", "3.4").holds(TraitName::CamelCaseActionType));
        assert!(traits("1.14.0", "3.4").holds(TraitName::CamelCaseActionType));
    }

    #[test]
    fn a_query_the_database_refuses_is_answered_500_by_orion_3_0_0_to_4_2_0() {
        assert!(!traits("2.5.0", "3.6").holds(TraitName::DatabaseErrorAnswered));
        assert!(traits("3.0.0", "4.4").holds(TraitName::DatabaseErrorAnswered));
        assert!(traits("4.2.0", "6.0").holds(TraitName::DatabaseErrorAnswered));
        assert!(!traits("4.3.0", "6.0").holds(TraitName::DatabaseErrorAnswered));
    }

    #[test]
    fn a_page_in_flight_while_orion_stops_is_answered_empty_from_orion_4_3_0() {
        assert!(!traits("2.4.0", "3.6").holds(TraitName::StopAnsweredEmpty));
        assert!(!traits("4.2.0", "6.0").holds(TraitName::StopAnsweredEmpty));
        assert!(traits("4.3.0", "6.0").holds(TraitName::StopAnsweredEmpty));
    }

    #[test]
    fn dates_are_rendered_through_one_shared_buffer_before_orion_2_5_0() {
        assert!(traits("1.13.0", "3.4").holds(TraitName::RacyDates));
        assert!(traits("2.4.0", "3.6").holds(TraitName::RacyDates));
        assert!(!traits("2.5.0", "3.6").holds(TraitName::RacyDates));
        assert!(!traits("4.7.0", "8.0").holds(TraitName::RacyDates));
    }

    #[test]
    fn orion_1_13_0_repeats_a_builtin_key_and_forwards_only_ngsiv1() {
        let traits = traits("1.13.0", "3.4");

        assert!(traits.holds(TraitName::RepeatedBuiltinKey));
        assert!(traits.holds(TraitName::LegacyForwarding));
        assert!(!traits.holds(TraitName::DateExpiresBuiltin));
        assert!(!traits.holds(TraitName::UpsertOption));
    }

    #[test]
    fn a_snapshot_kept_apart_by_traits_is_named_after_their_values() {
        let traits = traits("3.11.0", "6.0");

        assert_eq!(traits.snapshot_suffix(&[]), None);
        assert_eq!(
            traits.snapshot_suffix(&[TraitName::ServicePath, TraitName::SkipForwarding]),
            Some("servicePath-true_skipForwarding-true".to_owned())
        );
    }
}
