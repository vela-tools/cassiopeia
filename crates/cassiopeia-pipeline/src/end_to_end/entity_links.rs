//! Mapping format v5 records that describe several entities, linked by the identifiers `ids` holds,
//! and entity templates that produce one entity per item of a list with `each`, run end to end.

use crate::end_to_end::harness::{RunBinding, RunInput, RunOutcome, STORES, run_end_to_end};
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, expander_code::ExpanderCode, extractor_code::ExtractorCode};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// The flight of the "Link the entities of a record" example, its operator and its aircraft models.
const FLIGHT: &str = r#"{
    version: "v5",
    entities: {
        flight: {
            id: "urn:ngsi-ld:Flight:{{ flight_no }}-{{ date }}",
            type: "Flight",
            scope: "/{{ airline }}",
            expiresAt: "{{ valid_until }}",
            delay: { value: "{{ delay_min }}", as: "integer", unitCode: "MIN", observedAt: "{{ reported_at }}", accuracy: { value: 2 } },
            departureTime: { value: "{{ std }}", valueType: "DateTime" },
            track: { type: "GeoProperty", value: "{{ track }}", geometry: { type: "LineString", convert: "first" } },
            gate: { type: "GeoProperty", value: { type: "Point", coordinates: ["{{ gate_lon }}", "{{ gate_lat }}"] } },
            name: { type: "LanguageProperty", languageMap: { en: "{{ name_en }}", "pt-BR": "{{ name_pt }}" } },
            category: { type: "VocabProperty", vocab: "{{ category }}" },
            stopMinutes: { type: "ListProperty", valueList: "{{ stops | split(pat=',') }}", as: "integer" },
            payload: { type: "JsonProperty", json: "{{ raw }}" },
            gateInfo: { value: { terminal: "{{ terminal }}", gate: "{{ gate }}" } },
            operator: { type: "Relationship", object: "{{ ids.operator }}", objectType: "Organization" },
            servesAirport: [
                { type: "Relationship", object: "urn:ngsi-ld:Airport:{{ from }}", datasetId: "urn:ngsi-ld:Dataset:departure" },
                { type: "Relationship", object: "urn:ngsi-ld:Airport:{{ to }}", datasetId: "urn:ngsi-ld:Dataset:arrival" },
            ],
            aircraftModels: { type: "ListRelationship", objectList: "{{ ids.models }}", objectType: "AircraftModel" },
        },
        operator: {
            id: "urn:ngsi-ld:Organization:{{ operator_id }}",
            type: "Organization",
            name: { value: "{{ operator_name }}" },
        },
        models: {
            each: "{{ equipment | tokens }}",
            id: "urn:ngsi-ld:AircraftModel:{{ item }}",
            type: "AircraftModel",
            code: { value: "{{ item }}" },
        },
    },
}"#;

/// The entity types the flight example writes, each to an output of its own.
const FLIGHT_TYPES: [&str; 3] = ["Flight", "Organization", "AircraftModel"];

/// The one record of the flight example.
fn flight_record() -> Value {
    json!([{
        "flight_no": "ZZ 271", "date": "2026-11-12", "airline": "ExampleAir", "valid_until": "2026-11-13T00:00:00Z",
        "delay_min": "12", "reported_at": "2026-11-12T08:05:00+01:00", "std": "2026-11-12 07:40:00",
        "track": "{\"type\":\"LineString\",\"coordinates\":[[16.57,48.11],[14.19,48.23]]}",
        "gate_lon": "16.5633", "gate_lat": "48.1203", "name_en": "Vienna to Linz", "name_pt": "Viena para Linz",
        "category": "scheduled", "stops": "5,12", "raw": "{\"source\":\"aodb\",\"rev\":3}", "terminal": "3", "gate": "F12",
        "operator_id": "ZZ", "operator_name": "Example Air", "from": "VIE", "to": "LNZ", "equipment": "E95 DH4"
    }])
}

/// What `mapping` writes for `records`, on every store, into files in the representation
/// `output_extra` selects.
fn run(mapping: &'static str, records: &Value, entity_types: &[&str], output_extra: &str) -> Vec<RunOutcome> {
    STORES
        .into_iter()
        .map(|store| {
            run_end_to_end(
                store,
                &[RunInput {
                    binding: RunBinding::Mapping(mapping),
                    // Every store runs over its own copy of the records.
                    records: records.clone(),
                }],
                entity_types,
                output_extra,
            )
        })
        .collect()
}

/// The entities the output file of `entity_type` holds, in its order.
fn written(outcome: &RunOutcome, entity_type: &str) -> Value {
    let (_, content) = outcome
        .files
        .iter()
        .find(|(path, _)| path.file_name().is_some_and(|name| name.to_string_lossy() == format!("{entity_type}.json")))
        .unwrap_or_else(|| panic!("no output of {entity_type} among {:?}", outcome.files.keys()));
    serde_json::from_str(content).unwrap()
}

/// The written entity whose `id` is `id`.
fn entity<'a>(outcome: &'a RunOutcome, id: &str) -> &'a Value {
    outcome
        .entities
        .iter()
        .find(|entity| entity["id"] == id)
        .unwrap_or_else(|| panic!("no entity {id} among {:?}", outcome.entities))
}

/// Asserts that `actual` is `expected`, member order included, as the two are written.
fn assert_written_as(actual: &Value, expected: &Value) {
    assert_eq!(serde_json::to_string_pretty(actual).unwrap(), serde_json::to_string_pretty(expected).unwrap());
}

#[test]
fn the_flight_example_writes_its_four_entities_each_to_the_output_of_its_type() {
    for outcome in run(FLIGHT, &flight_record(), &FLIGHT_TYPES, "") {
        assert_written_as(
            &written(&outcome, "Flight"),
            &json!([{
                "id": "urn:ngsi-ld:Flight:ZZ%20271-2026-11-12",
                "type": "Flight",
                "scope": "/ExampleAir",
                "expiresAt": "2026-11-13T00:00:00Z",
                "delay": { "type": "Property", "value": 12, "observedAt": "2026-11-12T07:05:00Z", "unitCode": "MIN", "accuracy": { "type": "Property", "value": 2 } },
                "departureTime": { "type": "Property", "value": "2026-11-12T07:40:00Z", "valueType": "DateTime" },
                "track": { "type": "GeoProperty", "value": { "type": "LineString", "coordinates": [[16.57, 48.11], [14.19, 48.23]] } },
                "gate": { "type": "GeoProperty", "value": { "type": "Point", "coordinates": [16.5633, 48.1203] } },
                "name": { "type": "LanguageProperty", "languageMap": { "en": "Vienna to Linz", "pt-BR": "Viena para Linz" } },
                "category": { "type": "VocabProperty", "vocab": "scheduled" },
                "stopMinutes": { "type": "ListProperty", "valueList": [5, 12] },
                "payload": { "type": "JsonProperty", "json": { "source": "aodb", "rev": 3 } },
                "gateInfo": { "type": "Property", "value": { "terminal": "3", "gate": "F12" } },
                "operator": { "type": "Relationship", "object": "urn:ngsi-ld:Organization:ZZ", "objectType": "Organization" },
                "servesAirport": [
                    { "type": "Relationship", "object": "urn:ngsi-ld:Airport:VIE", "datasetId": "urn:ngsi-ld:Dataset:departure" },
                    { "type": "Relationship", "object": "urn:ngsi-ld:Airport:LNZ", "datasetId": "urn:ngsi-ld:Dataset:arrival" }
                ],
                "aircraftModels": {
                    "type": "ListRelationship",
                    "objectList": [{ "object": "urn:ngsi-ld:AircraftModel:E95" }, { "object": "urn:ngsi-ld:AircraftModel:DH4" }],
                    "objectType": "AircraftModel"
                }
            }]),
        );
        assert_written_as(
            &written(&outcome, "Organization"),
            &json!([{ "id": "urn:ngsi-ld:Organization:ZZ", "type": "Organization", "name": { "type": "Property", "value": "Example Air" } }]),
        );
        assert_written_as(
            &written(&outcome, "AircraftModel"),
            &json!([
                { "id": "urn:ngsi-ld:AircraftModel:E95", "type": "AircraftModel", "code": { "type": "Property", "value": "E95" } },
                { "id": "urn:ngsi-ld:AircraftModel:DH4", "type": "AircraftModel", "code": { "type": "Property", "value": "DH4" } }
            ]),
        );
        assert_eq!(outcome.entities.len(), 4);
        assert_eq!(outcome.warnings, 0, "{:?}", outcome.diagnostics);
    }
}

#[test]
fn the_flight_example_derives_the_concise_and_simplified_representations() {
    for outcome in run(FLIGHT, &flight_record(), &FLIGHT_TYPES, r#", representation: "concise""#) {
        let flight = entity(&outcome, "urn:ngsi-ld:Flight:ZZ%20271-2026-11-12");
        assert_eq!(
            flight["operator"],
            json!({ "object": "urn:ngsi-ld:Organization:ZZ", "objectType": "Organization" })
        );
        assert_eq!(
            flight["aircraftModels"],
            json!({ "objectList": ["urn:ngsi-ld:AircraftModel:E95", "urn:ngsi-ld:AircraftModel:DH4"], "objectType": "AircraftModel" })
        );
        assert_eq!(entity(&outcome, "urn:ngsi-ld:AircraftModel:DH4")["code"], json!("DH4"));
        assert_eq!(outcome.entities.len(), 4);
    }
    for outcome in run(FLIGHT, &flight_record(), &FLIGHT_TYPES, r#", representation: "simplified""#) {
        let flight = entity(&outcome, "urn:ngsi-ld:Flight:ZZ%20271-2026-11-12");
        assert_eq!(flight["operator"], json!("urn:ngsi-ld:Organization:ZZ"));
        assert_eq!(
            flight["aircraftModels"],
            json!(["urn:ngsi-ld:AircraftModel:E95", "urn:ngsi-ld:AircraftModel:DH4"])
        );
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Organization:ZZ")["name"], json!("Example Air"));
        assert_eq!(outcome.entities.len(), 4);
    }
}

/// Stations, each read from a record of its own, and the operator the records share, which links
/// back to every station that names it.
const OPERATED: &str = r#"{
    version: "v5",
    entities: {
        station: {
            id: "urn:ngsi-ld:Station:{{ station_id }}",
            type: "Station",
            operator: { type: "Relationship", object: "{{ ids.operator }}" },
        },
        operator: {
            id: "urn:ngsi-ld:Organization:{{ operator_id }}",
            type: "Organization",
            operates: { type: "ListRelationship", objectList: "{{ ids.station }}" },
        },
    },
}"#;

#[test]
fn records_naming_one_operator_give_one_operator_that_links_back_to_every_station_in_source_order() {
    let records = json!([
        { "station_id": "S1", "operator_id": "O1" },
        { "station_id": "S2", "operator_id": "O1" },
    ]);
    for outcome in run(OPERATED, &records, &["Station", "Organization"], r#", representation: "simplified""#) {
        assert_eq!(written(&outcome, "Organization").as_array().map(Vec::len), Some(1));
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Organization:O1")["operates"],
            json!(["urn:ngsi-ld:Station:S1", "urn:ngsi-ld:Station:S2"])
        );
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Station:S2")["operator"], json!("urn:ngsi-ld:Organization:O1"));
        assert_eq!(outcome.warnings, 0, "{:?}", outcome.diagnostics);
    }
}

#[test]
fn an_absent_id_is_reported_once_per_entity_template_and_costs_only_its_entities() {
    let records = json!([
        { "station_id": "S1" },
        { "station_id": "S2" },
        { "operator_id": "O1" },
    ]);
    for outcome in run(OPERATED, &records, &["Station", "Organization"], r#", representation: "simplified""#) {
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Station:S1").get("operator"), None);
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Organization:O1").get("operates"), None);
        let absent = outcome.coded(DiagnosticCode::Expander(ExpanderCode::IdAbsent));
        let named: Vec<(&str, u64)> = absent.iter().map(|diagnostic| (diagnostic.headline.as_str(), diagnostic.occurrences)).collect();
        assert_eq!(
            named,
            [
                (
                    "The `id` of the entity template 'operator' resolved to nothing, so it names no 'Organization' entity",
                    2
                ),
                (
                    "The `id` of the entity template 'station' resolved to nothing, so it names no 'Station' entity",
                    1
                ),
            ]
        );
    }
}

/// Aircraft models, one per item of the record's equipment list, each with a code read from its
/// item.
const MODELS: &str = r#"{
    version: "v5",
    entities: {
        flight: { id: "urn:ngsi-ld:Flight:{{ flight_no }}", type: "Flight" },
        models: {
            each: "{{ equipment }}",
            id: "urn:ngsi-ld:AircraftModel:{{ item.id }}",
            type: "AircraftModel",
            code: { value: "{{ item.code | upper }}" },
        },
    },
}"#;

#[test]
fn two_items_giving_one_identifier_merge_into_one_entity() {
    let records = json!([{ "flight_no": "F1", "equipment": [{ "id": "a", "code": "x" }, { "id": "a", "code": "x" }] }]);
    for outcome in run(MODELS, &records, &["Flight", "AircraftModel"], r#", representation: "simplified""#) {
        assert_eq!(
            written(&outcome, "AircraftModel"),
            json!([{ "id": "urn:ngsi-ld:AircraftModel:a", "type": "AircraftModel", "code": "X" }])
        );
        assert_eq!(outcome.warnings, 0, "{:?}", outcome.diagnostics);
    }
}

#[test]
fn an_item_whose_attribute_fails_is_named_by_its_label_and_position() {
    let records = json!([{ "flight_no": "F1", "equipment": [{ "id": "a", "code": "x" }, { "id": "b" }] }]);
    for outcome in run(MODELS, &records, &["Flight", "AircraftModel"], r#", representation: "simplified""#) {
        assert_eq!(entity(&outcome, "urn:ngsi-ld:AircraftModel:b").get("code"), None);
        let failed = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable));
        assert_eq!(failed.len(), 1, "{:?}", outcome.diagnostics);
        assert!(failed[0].headline.contains("attribute `models[2].code` was dropped"), "{}", failed[0].headline);
    }
}

/// The stations of a feed read as one record, one entity per item of its list, each reading members
/// of its item and the feed's own system id beside them.
const STATION_FEED: &str = r#"{
    version: "v5",
    entities: {
        station: {
            each: "{{ stations }}",
            id: "urn:ngsi-ld:BikeStation:{{ item.station_id }}",
            type: "BikeStation",
            name: { value: "{{ item.name }}" },
            capacity: { value: "{{ item.capacity }}", as: "number" },
            system: { value: "{{ this.system_id }}" },
        },
    },
}"#;

#[test]
fn every_entity_an_each_gives_reads_its_own_item_and_the_whole_record_beside_it() {
    let records = json!([{
        "system_id": "city-bikes",
        "stations": [
            { "station_id": "S1", "name": "Main Square", "capacity": 20 },
            { "station_id": "S2", "name": "Market Hall", "capacity": 12 },
            { "station_id": "S3", "name": "Park Gate", "capacity": 16 },
        ],
    }]);
    for outcome in run(STATION_FEED, &records, &["BikeStation"], r#", representation: "simplified""#) {
        assert_written_as(
            &written(&outcome, "BikeStation"),
            &json!([
                { "id": "urn:ngsi-ld:BikeStation:S1", "type": "BikeStation", "name": "Main Square", "capacity": 20.0, "system": "city-bikes" },
                { "id": "urn:ngsi-ld:BikeStation:S2", "type": "BikeStation", "name": "Market Hall", "capacity": 12.0, "system": "city-bikes" },
                { "id": "urn:ngsi-ld:BikeStation:S3", "type": "BikeStation", "name": "Park Gate", "capacity": 16.0, "system": "city-bikes" },
            ]),
        );
    }
}

#[test]
fn an_each_that_fails_to_render_costs_only_the_entities_of_its_label() {
    let mapping = r#"{
        version: "v5",
        entities: {
            flight: { id: "urn:ngsi-ld:Flight:{{ flight_no }}", type: "Flight" },
            models: { each: "{{ equipment | split(pat=',') }}", id: "urn:ngsi-ld:AircraftModel:{{ item }}", type: "AircraftModel" },
        },
    }"#;
    let records = json!([{ "flight_no": "F1", "equipment": 7 }]);
    for outcome in run(mapping, &records, &["Flight", "AircraftModel"], "") {
        assert_eq!(outcome.entities.len(), 1);
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Flight:F1")["type"], json!("Flight"));
        assert_eq!(
            outcome.coded(DiagnosticCode::Expander(ExpanderCode::EachUnresolvable)).len(),
            1,
            "{:?}",
            outcome.diagnostics
        );
    }
}
