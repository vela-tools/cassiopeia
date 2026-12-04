//! The snapshot files of `cassiopeia-pipeline`'s `tests/fixtures/ngsi-v2` folder, read for the tests
//! of the NGSI-v2 ingest stage, so each entity is written once, in its fixture file.

use serde_json::{Map, Value};

/// A snapshot file of the fixtures folder: its name, for the messages of a test that asks for a line
/// it does not hold, and its whole text.
#[derive(Clone, Copy)]
pub(super) struct Fixture {
    /// The file's name.
    name: &'static str,
    /// The file's whole text.
    text: &'static str,
}

impl Fixture {
    /// The fixture file `name` holding `text`.
    const fn new(name: &'static str, text: &'static str) -> Fixture {
        Fixture { name, text }
    }

    /// The file's whole text.
    pub(super) const fn text(self) -> &'static str {
        self.text
    }

    /// The text of the line numbered `number`, counted from 1.
    fn line(self, number: usize) -> &'static str {
        let index = number
            .checked_sub(1)
            .unwrap_or_else(|| panic!("the lines of {} are counted from 1, not 0", self.name));
        self.text.lines().nth(index).unwrap_or_else(|| panic!("{} has no line {number}", self.name))
    }

    /// The entity on the line numbered `number`, as the line holds it.
    fn entity(self, number: usize) -> &'static str {
        self.line(number)
            .strip_prefix(r#"{"entity":"#)
            .and_then(|entity| entity.strip_suffix('}'))
            .unwrap_or_else(|| panic!("line {number} of {} is no entity line", self.name))
    }
}

/// `madrid-air-current.jsonl`, whole: its header, then E1 to E5.
pub(super) const CURRENT: Fixture = Fixture::new(
    "madrid-air-current.jsonl",
    include_str!("../../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/madrid-air-current.jsonl"),
);

/// `madrid-air-incremental.jsonl`, whole: its header, then E1 and E2.
pub(super) const INCREMENTAL: Fixture = Fixture::new(
    "madrid-air-incremental.jsonl",
    include_str!("../../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/madrid-air-incremental.jsonl"),
);

/// `shadowed-builtins.jsonl`: its header, then E1 with a user's `dateModified`, then an entity with
/// a user's `servicePath`.
const SHADOWED: Fixture = Fixture::new(
    "shadowed-builtins.jsonl",
    include_str!("../../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/shadowed-builtins.jsonl"),
);

/// `old-broker.jsonl`, whole: E1 and E3 without `servicePath`, as a broker older than Orion 3.11.0
/// serves them.
pub(super) const OLD_BROKER: Fixture = Fixture::new(
    "old-broker.jsonl",
    include_str!("../../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/old-broker.jsonl"),
);

/// `misshapen-entities.jsonl`, whole: three entity lines a record cannot hold, one without an `id`,
/// one whose `id` is no text and one without a `type`, then E1.
pub(super) const MISSHAPEN_ENTITIES: Fixture = Fixture::new(
    "misshapen-entities.jsonl",
    include_str!("../../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/misshapen-entities.jsonl"),
);

/// `misshapen-members.jsonl`, whole: the `Device` `a` with two members that are no attribute, `x`
/// and `y`, and the attributes `name` and `batteryLevel`.
pub(super) const MISSHAPEN_MEMBERS: Fixture = Fixture::new(
    "misshapen-members.jsonl",
    include_str!("../../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/misshapen-members.jsonl"),
);

/// `legacy-locations.jsonl`, whole: the `Zone` entities `Zone-1` to `Zone-24`, each with one
/// attribute `location`, whose values `Zone-1` to `Zone-10` give a geometry and `Zone-11` to
/// `Zone-24` give none.
pub(super) const LEGACY_LOCATIONS: Fixture = Fixture::new(
    "legacy-locations.jsonl",
    include_str!("../../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/legacy-locations.jsonl"),
);

/// The header of `madrid-air-current.jsonl`.
pub(super) fn current_header() -> &'static str {
    CURRENT.line(1)
}

/// E1, an `AirQualityObserved` with a plain id.
pub(super) fn e1() -> &'static str {
    CURRENT.entity(2)
}

/// E2, an `AirQualityObserved` whose id is already an NGSI-LD id.
pub(super) fn e2() -> &'static str {
    CURRENT.entity(3)
}

/// E3, a `Device` with a percent-encoded name, a `null` value and a name that is no plain name.
pub(super) fn e3() -> &'static str {
    CURRENT.entity(4)
}

/// E4, a `Device` whose id is already an NGSI-LD id.
pub(super) fn e4() -> &'static str {
    CURRENT.entity(5)
}

/// E5, an `Alert` in the root service path that expires.
pub(super) fn e5() -> &'static str {
    CURRENT.entity(6)
}

/// E1 with a user's attribute `dateModified`, which a broker serves in the builtin's place.
pub(super) fn shadowed_date_modified() -> &'static str {
    SHADOWED.entity(2)
}

/// An entity with a user's attribute `servicePath`, which a broker serves in the builtin's place.
pub(super) fn shadowed_service_path() -> &'static str {
    SHADOWED.entity(3)
}

/// The members of a served entity.
pub(super) fn served(entity: &str) -> Map<String, Value> {
    serde_json::from_str(entity).unwrap()
}

/// A snapshot of `header` and one entity line per entity of `entities`.
pub(super) fn snapshot(header: &str, entities: &[&str]) -> String {
    entities
        .iter()
        .fold(format!("{header}\n"), |text, entity| text + "{\"entity\":" + entity + "}\n")
}
