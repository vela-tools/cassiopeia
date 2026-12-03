//! The template forms a mapping of the entities of an NGSI-v2 context broker relies on, run end to
//! end in mapping format v5 over records that hold an `entity` and an `attributes` object: a scope
//! written behind a test of its shape, an id and a Relationship object kept or wrapped by one
//! template, a guard over a member missing at any depth, a member whose name is no plain name read
//! through brackets, a time read from the text a broker writes or from one of two metadata, and a
//! value a broker could not expand written whole.

use crate::end_to_end::{
    harness::{RunOutcome, SIMPLIFIED, entity_ids},
    mapping_v5::{entity, run},
    mapping_v5_values::{assert_silent, the_only_warning},
};
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, expander_code::ExpanderCode, extractor_code::ExtractorCode};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// The scope of an entity in its service path, written only where the path is a legal scope: `/`,
/// and a path with a level that starts with a digit, are none (ETSI GS CIM 009 v1.9.1 clause 4.18).
macro_rules! guarded_scope {
    () => {
        "{% if entity.servicePath and entity.servicePath is matching(pat='^(/[A-Za-z][A-Za-z0-9_]*)+$') %}{{ entity.servicePath }}{% endif %}"
    };
}

/// The id of both kinds: an entity id in the `urn:ngsi-ld:` namespace kept as it is, and any other
/// wrapped as a `Device`'s.
macro_rules! id_of_both_kinds {
    () => {
        "{% if entity.id is starting_with(pat='urn:ngsi-ld:') %}{{ entity.id | safe }}{% else %}urn:ngsi-ld:Device:{{ entity.id }}{% endif %}"
    };
}

/// The Relationship object of both kinds: the value of `refDevice` kept or wrapped as the id of
/// both kinds keeps or wraps an id, behind a guard over that value.
macro_rules! object_of_both_kinds {
    () => {
        "{% if attributes.refDevice.value %}{% if attributes.refDevice.value is starting_with(pat='urn:ngsi-ld:') %}{{ attributes.refDevice.value | safe }}{% else %}urn:ngsi-ld:Device:{{ attributes.refDevice.value }}{% endif %}{% endif %}"
    };
}

/// The observed time of `NO2` from either metadata: its `TimeInstant`, else its `timestamp`.
macro_rules! observed_time {
    () => {
        "{% if attributes.NO2.metadata.TimeInstant %}{{ attributes.NO2.metadata.TimeInstant.value }}{% elif attributes.NO2.metadata.timestamp %}{{ attributes.NO2.metadata.timestamp.value }}{% endif %}"
    };
}

/// The value of `temperature-max`, a name that is no plain name, read through brackets behind a
/// guard.
macro_rules! guarded_bracket_read {
    () => {
        "{% if attributes['temperature-max'] %}{{ attributes['temperature-max'].value }}{% endif %}"
    };
}

/// A mapping format v5 document with one entity template, `station`, of type `AirQualityObserved`,
/// identified and named by the record's entity id, whose further members are what the pieces
/// `$members` write, joined.
macro_rules! station_mapping {
    ($($members:expr),+ $(,)?) => {
        concat!(
            r#"{ version: "v5", entities: { station: { id: "urn:ngsi-ld:AirQualityObserved:{{ entity.id }}", type: "AirQualityObserved", name: { value: "{{ entity.id }}" }, "#,
            $($members),+,
            " } } }"
        )
    };
}

/// A device per record, identified by the id of both kinds and named by the record's entity id.
const DEVICE: &str = concat!(
    r#"{ version: "v5", entities: { device: { id: ""#,
    id_of_both_kinds!(),
    r#"", type: "Device", name: { value: "{{ entity.id }}" } } } }"#,
);

/// The device of [`DEVICE`] beside a station per record, identified by the record's entity id as
/// any inserted value is and named by it, whose `refDevice` is the Relationship object of both
/// kinds.
const DEVICE_AND_STATION: &str = concat!(
    r#"{ version: "v5", entities: { device: { id: ""#,
    id_of_both_kinds!(),
    r#"", type: "Device", name: { value: "{{ entity.id }}" } }, station: { id: "urn:ngsi-ld:AirQualityObserved:{{ entity.id }}", type: "AirQualityObserved", name: { value: "{{ entity.id }}" }, refDevice: { type: "Relationship", object: ""#,
    object_of_both_kinds!(),
    r#"" } } } }"#,
);

/// One mapping of broker records: a device identified by the id of both kinds, in the scope of its
/// service path where that is a legal scope, with the guarded bracket read and the observed time.
const BROKER_DEVICE: &str = concat!(
    r#"{ version: "v5", entities: { device: { id: ""#,
    id_of_both_kinds!(),
    r#"", type: "Device", scope: ""#,
    guarded_scope!(),
    r#"", temperatureMax: { value: ""#,
    guarded_bracket_read!(),
    r#"" }, NO2: { value: "{{ attributes.NO2.value }}", observedAt: ""#,
    observed_time!(),
    r#"" } } } }"#,
);

/// Each entity id the id of both kinds is given, and the id it gives for it.
const IDS: [(&str, &str); 6] = [
    ("d-17", "urn:ngsi-ld:Device:d-17"),
    ("A^17", "urn:ngsi-ld:Device:A%5E17"),
    ("urn:example:7", "urn:ngsi-ld:Device:urn:example:7"),
    ("urn:ngsi-ld:Device:d-18", "urn:ngsi-ld:Device:d-18"),
    // Kept, not encoded a second time.
    ("urn:ngsi-ld:Device:a%20b", "urn:ngsi-ld:Device:a%20b"),
    // The prefix is compared as written.
    ("URN:NGSI-LD:Device:d-20", "urn:ngsi-ld:Device:URN:NGSI-LD:Device:d-20"),
];

/// The entity types the mappings of this module write.
const TYPES: [&str; 2] = ["AirQualityObserved", "Device"];

/// The station `outcome` wrote for the record of the entity `id`.
fn station<'outcome>(outcome: &'outcome RunOutcome, id: &str) -> &'outcome Value {
    entity(outcome, &format!("urn:ngsi-ld:AirQualityObserved:{id}"))
}

/// The entity of type `kind` `outcome` wrote whose `name` is `name`, in the simplified
/// representation.
fn named<'outcome>(outcome: &'outcome RunOutcome, kind: &str, name: &str) -> &'outcome Value {
    outcome
        .entities
        .iter()
        .find(|written| written["type"] == kind && written["name"] == name)
        .unwrap_or_else(|| panic!("no {kind} named {name} among {:?}", outcome.entities))
}

#[test]
fn a_scope_template_with_empty_output_gives_no_scope() {
    const SCOPED: &str = station_mapping!(r#"scope: ""#, guarded_scope!(), r#"""#);
    let records = json!([
        { "entity": { "id": "s-1", "servicePath": "/" }, "attributes": {} },
        { "entity": { "id": "s-2", "servicePath": "/2026/Stations" }, "attributes": {} },
        { "entity": { "id": "s-3" }, "attributes": {} },
    ]);

    for outcome in run(SCOPED, &records, &TYPES, "") {
        for id in ["s-1", "s-2", "s-3"] {
            assert_eq!(station(&outcome, id).get("scope"), None, "{id}");
        }
        assert_silent(&outcome);
    }
}

#[test]
fn a_guarded_scope_gives_the_path_when_it_is_legal() {
    const SCOPED: &str = station_mapping!(r#"scope: ""#, guarded_scope!(), r#"""#);
    let records = json!([{ "entity": { "id": "s-1", "servicePath": "/Madrid/Stations" }, "attributes": {} }]);

    for outcome in run(SCOPED, &records, &TYPES, "") {
        assert_eq!(station(&outcome, "s-1")["scope"], json!("/Madrid/Stations"));
        assert_silent(&outcome);
    }
}

#[test]
fn a_uri_template_with_tags_keeps_one_id_and_wraps_another() {
    let records = IDS.iter().map(|(id, _)| json!({ "entity": { "id": id }, "attributes": {} })).collect::<Value>();

    for outcome in run(DEVICE, &records, &TYPES, SIMPLIFIED) {
        for (id, written) in IDS {
            assert_eq!(entity(&outcome, written)["name"], json!(id), "{id}");
        }
        assert_eq!(outcome.entities.len(), IDS.len(), "{:?}", outcome.entities);
        assert_silent(&outcome);
    }
}

#[test]
fn an_id_in_the_namespace_that_is_no_urn_costs_its_entity() {
    let records = json!([{ "entity": { "id": "urn:ngsi-ld:Device:a{b" }, "attributes": {} }]);

    for outcome in run(DEVICE_AND_STATION, &records, &TYPES, SIMPLIFIED) {
        assert_eq!(
            entity_ids(&outcome),
            ["urn:ngsi-ld:AirQualityObserved:urn:ngsi-ld:Device:a%7Bb"],
            "{:?}",
            outcome.diagnostics
        );
        the_only_warning(&outcome, DiagnosticCode::Expander(ExpanderCode::IdNotAUri));
    }
}

#[test]
fn a_guarded_object_template_gives_nothing_without_the_attribute() {
    let records = json!([
        { "entity": { "id": "s-1" }, "attributes": { "refDevice": { "type": "Relationship", "value": "d-17" } } },
        { "entity": { "id": "s-2" }, "attributes": { "refDevice": { "type": "Relationship", "value": "urn:ngsi-ld:Device:d-18" } } },
        { "entity": { "id": "s-3" }, "attributes": {} },
        { "entity": { "id": "s-4" }, "attributes": { "refDevice": { "type": "Relationship" } } },
    ]);

    for outcome in run(DEVICE_AND_STATION, &records, &TYPES, SIMPLIFIED) {
        assert_eq!(station(&outcome, "s-1")["refDevice"], json!("urn:ngsi-ld:Device:d-17"));
        assert_eq!(station(&outcome, "s-2")["refDevice"], json!("urn:ngsi-ld:Device:d-18"));
        for id in ["s-3", "s-4"] {
            assert_eq!(station(&outcome, id).get("refDevice"), None, "{id}");
        }
        assert_silent(&outcome);
    }
}

#[test]
fn the_object_of_both_kinds_names_what_the_id_of_both_kinds_names() {
    let records = IDS
        .iter()
        .map(|(id, _)| json!({ "entity": { "id": id }, "attributes": { "refDevice": { "type": "Relationship", "value": id } } }))
        .collect::<Value>();

    for outcome in run(DEVICE_AND_STATION, &records, &TYPES, SIMPLIFIED) {
        for (id, written) in IDS {
            assert_eq!(named(&outcome, "Device", id)["id"], json!(written), "{id}");
            assert_eq!(named(&outcome, "AirQualityObserved", id)["refDevice"], json!(written), "{id}");
        }
        assert_silent(&outcome);
    }
}

#[test]
fn a_guarded_bracket_read_gives_the_value() {
    const GUARDED: &str = station_mapping!(r#"temperatureMax: { value: ""#, guarded_bracket_read!(), r#"" }"#);
    let records = json!([{ "entity": { "id": "s-1" }, "attributes": { "temperature-max": { "value": 41.5 } } }]);

    for outcome in run(GUARDED, &records, &TYPES, SIMPLIFIED) {
        assert_eq!(station(&outcome, "s-1")["temperatureMax"], json!(41.5));
        assert_silent(&outcome);
    }
}

#[test]
fn a_guarded_bracket_read_of_a_missing_member_gives_nothing() {
    const GUARDED: &str = station_mapping!(r#"temperatureMax: { value: ""#, guarded_bracket_read!(), r#"" }"#);
    let records = json!([{ "entity": { "id": "s-1" }, "attributes": { "temperature-min": { "value": 3.5 } } }]);

    for outcome in run(GUARDED, &records, &TYPES, SIMPLIFIED) {
        assert_eq!(station(&outcome, "s-1").get("temperatureMax"), None);
        assert_silent(&outcome);
    }
}

#[test]
fn an_unguarded_bracket_read_of_a_missing_member_fails_the_template() {
    const UNGUARDED: &str = station_mapping!(r#"temperatureMax: { value: "{{ attributes['temperature-max'].value }}" }"#);
    let records = json!([{ "entity": { "id": "s-1" }, "attributes": { "temperature-min": { "value": 3.5 } } }]);

    for outcome in run(UNGUARDED, &records, &TYPES, SIMPLIFIED) {
        assert_eq!(station(&outcome, "s-1").get("temperatureMax"), None);
        the_only_warning(&outcome, DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable));
    }
}

#[test]
fn a_bracket_read_takes_a_name_with_a_colon() {
    const COLON: &str = station_mapping!(r#"geoTemp: { value: "{{ attributes['geo:temp'].value }}" }"#);
    let records = json!([{ "entity": { "id": "s-1" }, "attributes": { "geo:temp": { "value": "warm" } } }]);

    for outcome in run(COLON, &records, &TYPES, SIMPLIFIED) {
        assert_eq!(station(&outcome, "s-1")["geoTemp"], json!("warm"));
        assert_silent(&outcome);
    }
}

#[test]
fn a_date_time_value_type_reads_the_brokers_text() {
    const DATED: &str = station_mapping!(r#"dateObserved: { value: "{{ attributes.dateObserved.value }}", valueType: "DateTime" }"#);
    let records = json!([{
        "entity": { "id": "s-1" },
        "attributes": { "dateObserved": { "type": "DateTime", "value": "2026-12-02T09:50:00.000Z" } },
    }]);

    for outcome in run(DATED, &records, &TYPES, "") {
        assert_eq!(
            station(&outcome, "s-1")["dateObserved"],
            json!({ "type": "Property", "value": "2026-12-02T09:50:00Z", "valueType": "DateTime" })
        );
        assert_silent(&outcome);
    }
}

#[test]
fn an_observed_time_falls_back_from_one_metadata_to_another() {
    const OBSERVED: &str = station_mapping!(r#"NO2: { value: "{{ attributes.NO2.value }}", observedAt: ""#, observed_time!(), r#"" }"#);
    let time_instant = json!({ "type": "DateTime", "value": "2026-12-02T09:50:00.000Z" });
    let timestamp = json!({ "type": "DateTime", "value": "2026-12-02T09:55:00.000Z" });
    let records = json!([
        { "entity": { "id": "s-1" }, "attributes": { "NO2": { "type": "Number", "value": 22, "metadata": { "TimeInstant": time_instant } } } },
        { "entity": { "id": "s-2" }, "attributes": { "NO2": { "type": "Number", "value": 22, "metadata": { "timestamp": timestamp } } } },
        {
            "entity": { "id": "s-3" },
            "attributes": { "NO2": { "type": "Number", "value": 22, "metadata": { "TimeInstant": time_instant, "timestamp": timestamp } } },
        },
        { "entity": { "id": "s-4" }, "attributes": { "NO2": { "type": "Number", "value": 22 } } },
        { "entity": { "id": "s-5" }, "attributes": { "NO2": { "type": "Number", "value": 22, "metadata": {} } } },
        { "entity": { "id": "s-6" }, "attributes": {} },
    ]);

    for outcome in run(OBSERVED, &records, &TYPES, "") {
        for (id, observed) in [
            ("s-1", "2026-12-02T09:50:00Z"),
            ("s-2", "2026-12-02T09:55:00Z"),
            ("s-3", "2026-12-02T09:50:00Z"),
        ] {
            assert_eq!(
                station(&outcome, id)["NO2"],
                json!({ "type": "Property", "value": 22, "observedAt": observed }),
                "{id}"
            );
        }
        for id in ["s-4", "s-5"] {
            assert_eq!(station(&outcome, id)["NO2"], json!({ "type": "Property", "value": 22 }), "{id}");
        }
        assert_eq!(station(&outcome, "s-6").get("NO2"), None);
        assert_silent(&outcome);
    }
}

#[test]
fn a_json_property_keeps_keys_a_broker_would_expand() {
    const CONFIGURED: &str = station_mapping!(r#"config: { type: "JsonProperty", json: "{{ attributes.config.value }}" }"#);
    let config = json!({ "@context": "https://example.org/c.jsonld", "id": 5, "type": 3, "on": true });
    let records = json!([{ "entity": { "id": "s-1" }, "attributes": { "config": { "type": "StructuredValue", "value": config } } }]);

    for outcome in run(CONFIGURED, &records, &TYPES, "") {
        assert_eq!(station(&outcome, "s-1")["config"], json!({ "type": "JsonProperty", "json": config }));
        assert_silent(&outcome);
    }
}

#[test]
fn one_mapping_of_broker_records_writes_the_entities_expected() {
    let records = json!([
        {
            "entity": { "id": "d-17", "type": "Device", "servicePath": "/Madrid/Stations" },
            "attributes": {
                "temperature-max": { "type": "Number", "value": 41.5 },
                "NO2": { "type": "Number", "value": 22, "metadata": { "TimeInstant": { "type": "DateTime", "value": "2026-12-02T09:50:00.000Z" } } },
            },
        },
        {
            "entity": { "id": "urn:ngsi-ld:Device:a%20b", "type": "Device", "servicePath": "/" },
            "attributes": {
                "NO2": { "type": "Number", "value": 31, "metadata": { "timestamp": { "type": "DateTime", "value": "2026-12-02T09:55:00.000Z" } } },
            },
        },
    ]);

    for outcome in run(BROKER_DEVICE, &records, &TYPES, "") {
        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:Device:a%20b", "urn:ngsi-ld:Device:d-17"]);
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Device:d-17"),
            &json!({
                "id": "urn:ngsi-ld:Device:d-17",
                "type": "Device",
                "scope": "/Madrid/Stations",
                "temperatureMax": { "type": "Property", "value": 41.5 },
                "NO2": { "type": "Property", "value": 22, "observedAt": "2026-12-02T09:50:00Z" },
            })
        );
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Device:a%20b"),
            &json!({
                "id": "urn:ngsi-ld:Device:a%20b",
                "type": "Device",
                "NO2": { "type": "Property", "value": 31, "observedAt": "2026-12-02T09:55:00Z" },
            })
        );
        assert_silent(&outcome);
    }
}
