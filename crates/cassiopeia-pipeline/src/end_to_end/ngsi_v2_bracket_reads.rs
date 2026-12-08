//! The forms the NGSI-v2 scaffold writes for an attribute whose name is no plain name, run end to
//! end in mapping format v5 over records that hold an `entity` and an `attributes` object: a
//! Relationship's object read as one optional expression, which gives one object per item of an
//! array and keeps an id as written, and a value read behind a guard, decoded or not, which gives
//! nothing for a member the record lacks or holds as `null`.

use crate::end_to_end::{
    harness::{RunOutcome, SIMPLIFIED},
    mapping_v5::{entity, run},
    mapping_v5_values::assert_silent,
};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A station per record, identified and named by the record's entity id, whose attributes are read
/// as the scaffold reads names that are no plain names.
const STATION: &str = r#"{
    version: "v5",
    entities: {
        station: {
            id: "urn:ngsi-ld:AirQualityObserved:{{ entity.id }}",
            type: "AirQualityObserved",
            name: { value: "{{ entity.id }}" },
            hasPart: { type: "Relationship", object: ["{{ attributes?['ns:hasPart']?.value or none }}"] },
            madeBy: { type: "Relationship", object: "{{ attributes?['ns:madeBy']?.value or none }}" },
            displayName: { value: "{% if attributes['display-name'].value %}{{ attributes['display-name'].value | percent_decode }}{% endif %}" },
            temperatureMax: { value: "{% if attributes['temperature-max'] %}{{ attributes['temperature-max'].value }}{% endif %}" },
        },
    },
}"#;

/// The members of the station that read attributes.
const READ: [&str; 4] = ["hasPart", "madeBy", "displayName", "temperatureMax"];

/// The station `outcome` wrote for the record of the entity `id`.
fn station<'outcome>(outcome: &'outcome RunOutcome, id: &str) -> &'outcome Value {
    entity(outcome, &format!("urn:ngsi-ld:AirQualityObserved:{id}"))
}

#[test]
fn a_bracket_read_gives_one_object_per_item_and_keeps_an_id_as_written() {
    let records = json!([
        {
            "entity": { "id": "s-1" },
            "attributes": {
                "ns:hasPart": { "type": "Relationship", "value": "urn:ngsi-ld:Part:p-1" },
                "ns:madeBy": { "type": "Relationship", "value": "urn:ngsi-ld:Maker:a%20b" },
                "display-name": { "type": "Text", "value": "A%20B" },
                "temperature-max": { "type": "Number", "value": 41.5 },
            },
        },
        {
            "entity": { "id": "s-2" },
            "attributes": { "ns:hasPart": { "type": "Relationship", "value": ["urn:ngsi-ld:Part:p-2", "urn:ngsi-ld:Part:p-3"] } },
        },
    ]);

    for outcome in run(STATION, &records, &["AirQualityObserved"], SIMPLIFIED) {
        let first = station(&outcome, "s-1");
        assert_eq!(first["hasPart"], json!("urn:ngsi-ld:Part:p-1"));
        assert_eq!(first["madeBy"], json!("urn:ngsi-ld:Maker:a%20b"));
        assert_eq!(first["displayName"], json!("A B"));
        assert_eq!(first["temperatureMax"], json!(41.5));
        assert_eq!(station(&outcome, "s-2")["hasPart"], json!(["urn:ngsi-ld:Part:p-2", "urn:ngsi-ld:Part:p-3"]));
        assert_silent(&outcome);
    }
}

#[test]
fn a_bracket_read_of_a_member_missing_or_null_gives_nothing() {
    let records = json!([
        { "entity": { "id": "s-1" }, "attributes": {} },
        {
            "entity": { "id": "s-2" },
            "attributes": {
                "ns:hasPart": { "type": "Relationship" },
                "ns:madeBy": { "type": "Relationship" },
                "display-name": { "type": "Text" },
                "temperature-max": { "type": "Number" },
            },
        },
        {
            "entity": { "id": "s-3" },
            "attributes": {
                "ns:hasPart": { "type": "Relationship", "value": null },
                "ns:madeBy": { "type": "Relationship", "value": null },
                "display-name": { "type": "Text", "value": null },
                "temperature-max": { "type": "Number", "value": null },
            },
        },
    ]);

    for outcome in run(STATION, &records, &["AirQualityObserved"], SIMPLIFIED) {
        for id in ["s-1", "s-2", "s-3"] {
            for member in READ {
                assert_eq!(station(&outcome, id).get(member), None, "{id} {member}");
            }
        }
        assert_silent(&outcome);
    }
}
