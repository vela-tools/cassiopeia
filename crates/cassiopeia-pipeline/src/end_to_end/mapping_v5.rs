//! Mapping format v5 run end to end: the documented example in every representation, a v5 mapping
//! beside a v4 one, and the identifiers and instances v5 writes.

use crate::end_to_end::{
    harness::{RunBinding, RunInput, RunOutcome, STORES, attempt_inputs_end_to_end, entity_ids, run_end_to_end},
    sensorthings::SERIES_OUTPUT,
};
use cassiopeia_diagnostic::code::{
    diagnostic_code::DiagnosticCode,
    expander_code::ExpanderCode,
    extractor_code::ExtractorCode,
    resolver_code::ResolverCode,
    transform_code::TransformCode,
};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::fs;
use temp_dir::TempDir;

/// The station of the "Document" example of mapping format v5.
const STATION: &str = r#"{
    version: "v5",
    entities: {
        station: {
            id: "urn:ngsi-ld:WeatherObserved:Station-{{ station_id }}",
            type: "WeatherObserved",
            temperature: { value: "{{ t }}", as: "number", observedAt: "{{ time }}", unitCode: "CEL" },
            refDevice: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ device_id }}", objectType: "Device" },
        },
    },
}"#;

/// The one record of the "Document" example.
fn station_record() -> Value {
    json!([{ "station_id": 7, "t": "21.5", "time": "2026-11-12 08:05:00", "device_id": "D 1" }])
}

/// What `mapping` writes for `records` into files in the representation `output_extra` selects.
pub(crate) fn run(mapping: &'static str, records: &Value, entity_types: &[&str], output_extra: &str) -> Vec<RunOutcome> {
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

/// The written entity whose `id` is `id`.
pub(crate) fn entity<'a>(outcome: &'a RunOutcome, id: &str) -> &'a Value {
    outcome
        .entities
        .iter()
        .find(|entity| entity["id"] == id)
        .unwrap_or_else(|| panic!("no entity {id} among {:?}", outcome.entities))
}

#[test]
fn the_documented_station_is_written_in_the_normalized_representation() {
    for outcome in run(STATION, &station_record(), &["WeatherObserved"], "") {
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:WeatherObserved:Station-7"),
            &json!({
                "id": "urn:ngsi-ld:WeatherObserved:Station-7",
                "type": "WeatherObserved",
                "temperature": { "type": "Property", "value": 21.5, "observedAt": "2026-11-12T08:05:00Z", "unitCode": "CEL" },
                "refDevice": { "type": "Relationship", "object": "urn:ngsi-ld:Device:D%201", "objectType": "Device" },
            })
        );
    }
}

#[test]
fn the_documented_station_is_written_in_the_concise_and_simplified_representations() {
    for outcome in run(STATION, &station_record(), &["WeatherObserved"], r#", representation: "concise""#) {
        let station = entity(&outcome, "urn:ngsi-ld:WeatherObserved:Station-7");
        assert_eq!(
            station["temperature"],
            json!({ "value": 21.5, "observedAt": "2026-11-12T08:05:00Z", "unitCode": "CEL" })
        );
        assert_eq!(station["refDevice"], json!({ "object": "urn:ngsi-ld:Device:D%201", "objectType": "Device" }));
    }
    for outcome in run(STATION, &station_record(), &["WeatherObserved"], r#", representation: "simplified""#) {
        let station = entity(&outcome, "urn:ngsi-ld:WeatherObserved:Station-7");
        assert_eq!(station["temperature"], json!(21.5));
        assert_eq!(station["refDevice"], json!("urn:ngsi-ld:Device:D%201"));
    }
}

#[test]
fn a_v4_and_a_v5_mapping_run_side_by_side() {
    const COUNTER: &str = r#"{ version: "v4", dataModel: "Counter", identity: { entityName: "{{ id }}" }, attributes: { count: { source: "{{ count }}" } } }"#;
    for store in STORES {
        let outcome = run_end_to_end(
            store,
            &[
                RunInput {
                    binding: RunBinding::Mapping(COUNTER),
                    records: json!([{ "id": "a", "count": 3 }]),
                },
                RunInput {
                    binding: RunBinding::Mapping(STATION),
                    records: station_record(),
                },
            ],
            &["Counter", "WeatherObserved"],
            "",
        );

        assert_eq!(
            entity_ids(&outcome),
            ["urn:ngsi-ld:Counter:a", "urn:ngsi-ld:WeatherObserved:Station-7"],
            "{store:?}"
        );
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Counter:a")["count"]["value"], "3", "{store:?}");
    }
}

/// A probe whose attributes each read one field of its record as the value table of mapping format
/// v5 declares them.
const PROBE: &str = r#"{
    version: "v5",
    entities: {
        probe: {
            id: "urn:ngsi-ld:Probe:{{ id }}",
            type: "Probe",
            kept: { value: "{{ t }}" },
            number: { value: "{{ t }}", as: "number" },
            literal: { value: 21.5 },
            flag: { value: true },
            pair: { value: { a: "{{ x }}", b: "{{ y }}" } },
            whole: { value: "{{ o }}" },
            spot: { type: "GeoProperty", value: { type: "Point", coordinates: ["{{ lon }}", "{{ lat }}"] } },
            label: { type: "LanguageProperty", languageMap: { en: "{{ en }}", "pt-BR": "{{ pt }}", "@none": "{{ any }}" } },
            status: { type: "VocabProperty", vocab: "{{ c }}" },
            home: { type: "VocabProperty", vocab: "{{ web }}", as: "iri" },
            codes: { type: "ListProperty", valueList: "{{ l }}" },
            payload: { type: "JsonProperty", json: "{{ j }}" },
            due: { value: "{{ s }}", valueType: "DateTime" },
            reading: { value: "{{ r }}", observedAt: "{{ at }}" },
            lines: { type: "ListRelationship", objectList: { each: "{{ lines | tokens }}", object: "urn:ngsi-ld:Line:{{ item }}" } },
        },
    },
}"#;

#[test]
fn every_value_keeps_its_type_or_reads_as_its_declaration_says() {
    let records = json!([{
        "id": "1", "t": 21.5, "x": "on", "o": { "v": 1, "u": null }, "lon": "16.37", "lat": "48.2",
        "en": "Square", "pt": "Praça", "any": "Platz", "c": "scheduled", "web": "HTTP://Example.org:80",
        "l": "[1,7,15]", "j": "{\"no2\":3}", "s": "2026-03-01T12:04:35+01:00", "r": 5,
        "at": "2026-03-01 11:04:35.712623891", "lines": "U1 U2",
    }, {
        "id": "2", "t": "21.5", "o": {}, "lat": "91", "lon": "16.37", "c": "two words", "l": ["a", null, "b"], "j": "12.5", "s": "tomorrow",
        "r": 6, "at": "soon",
    }]);
    for outcome in run(PROBE, &records, &["Probe"], r#", representation: "concise""#) {
        let first = entity(&outcome, "urn:ngsi-ld:Probe:1");
        assert_eq!(first["kept"], json!(21.5));
        assert_eq!(first["number"], json!(21.5));
        assert_eq!(first["literal"], json!(21.5));
        assert_eq!(first["flag"], json!(true));
        assert_eq!(first["pair"], json!({ "a": "on" }));
        assert_eq!(first["whole"], json!({ "v": 1 }));
        assert_eq!(first["spot"], json!({ "type": "Point", "coordinates": [16.37, 48.2] }));
        assert_eq!(first["label"], json!({ "languageMap": { "en": "Square", "pt-BR": "Praça", "@none": "Platz" } }));
        assert_eq!(first["status"], json!({ "vocab": "scheduled" }));
        assert_eq!(first["home"], json!({ "vocab": "http://example.org/" }));
        assert_eq!(first["codes"], json!([1, 7, 15]));
        assert_eq!(first["payload"], json!({ "json": { "no2": 3 } }));
        assert_eq!(first["due"], json!({ "value": "2026-03-01T11:04:35Z", "valueType": "DateTime" }));
        assert_eq!(first["reading"], json!({ "value": 5, "observedAt": "2026-03-01T11:04:35.712623Z" }));
        assert_eq!(first["lines"], json!({ "objectList": ["urn:ngsi-ld:Line:U1", "urn:ngsi-ld:Line:U2"] }));

        let second = entity(&outcome, "urn:ngsi-ld:Probe:2");
        assert_eq!(second["kept"], json!("21.5"));
        assert!(second.get("pair").is_none(), "{second}");
        assert!(second.get("whole").is_none(), "{second}");
        assert!(second.get("spot").is_none(), "{second}");
        assert!(second.get("status").is_none(), "{second}");
        assert_eq!(second["codes"], json!(["a", "b"]));
        assert!(second.get("payload").is_none(), "{second}");
        assert!(second.get("due").is_none(), "{second}");
        assert_eq!(second["reading"], json!(6));

        for code in [
            DiagnosticCode::Extractor(ExtractorCode::NullDropped),
            DiagnosticCode::Extractor(ExtractorCode::VocabUnreadable),
            DiagnosticCode::Extractor(ExtractorCode::JsonPayloadMisshapen),
            DiagnosticCode::Extractor(ExtractorCode::TimestampUnreadable),
        ] {
            assert!(!outcome.coded(code).is_empty(), "{code}: {:?}", outcome.diagnostics);
        }
    }
}

/// A sample whose object and list values are each read as the record holds it.
const SAMPLE: &str = r#"{
    version: "v5",
    entities: {
        sample: { id: "urn:ngsi-ld:Sample:{{ id }}", type: "Sample", reading: { value: "{{ r }}" }, series: { value: "{{ s }}" } },
    },
}"#;

#[test]
fn a_value_read_as_it_is_holding_only_nulls_is_dropped_with_a_warning_and_one_holding_more_is_written_without_them() {
    let records = json!([
        { "id": "1", "r": { "m": null }, "s": [null] },
        { "id": "2", "r": { "v": 1, "u": null }, "s": [1, null] },
    ]);
    for outcome in run(SAMPLE, &records, &["Sample"], "") {
        assert_eq!(
            entity_ids(&outcome),
            ["urn:ngsi-ld:Sample:1", "urn:ngsi-ld:Sample:2"],
            "{:?}",
            outcome.diagnostics
        );
        let only_nulls = entity(&outcome, "urn:ngsi-ld:Sample:1");
        assert!(only_nulls.get("reading").is_none(), "{only_nulls}");
        assert!(only_nulls.get("series").is_none(), "{only_nulls}");
        let some_nulls = entity(&outcome, "urn:ngsi-ld:Sample:2");
        assert_eq!(some_nulls["reading"]["value"], json!({ "v": 1 }));
        assert_eq!(some_nulls["series"]["value"], json!([1]));
        let mut only_null = outcome
            .coded(DiagnosticCode::Extractor(ExtractorCode::ValueOnlyNull))
            .into_iter()
            .map(|diagnostic| diagnostic.headline.as_str())
            .collect::<Vec<_>>();
        only_null.sort_unstable();
        assert_eq!(
            only_null,
            [
                r#"Attribute `sample.reading` dropped: `{"m":null}` is not a value holding something other than null"#,
                "Attribute `sample.series` dropped: `[null]` is not a value holding something other than null",
            ],
            "{:?}",
            outcome.diagnostics
        );
        assert_eq!(
            outcome.coded(DiagnosticCode::Extractor(ExtractorCode::NullDropped)).len(),
            2,
            "{:?}",
            outcome.diagnostics
        );
        assert_eq!(outcome.warnings, 4, "{:?}", outcome.diagnostics);
    }
}

/// A place whose address and payload are built from members that resolve to empty text, and to an
/// empty object.
const PLACE: &str = r#"{
    version: "v5",
    entities: {
        place: {
            id: "urn:ngsi-ld:Place:{{ id }}",
            type: "Place",
            address: { value: { street: "{{ street }}", note: "", tags: ["{{ tag }}"], extra: "{{ extra }}" } },
            payload: { type: "JsonProperty", json: { a: {}, b: "{{ b }}", c: "{{ extra }}" } },
        },
    },
}"#;

#[test]
fn a_member_that_resolves_to_empty_text_is_a_value_and_a_json_payload_keeps_every_member_as_built() {
    let records = json!([{ "id": "1", "street": "", "tag": "", "extra": {}, "b": "" }]);
    for outcome in run(PLACE, &records, &["Place"], "") {
        let place = entity(&outcome, "urn:ngsi-ld:Place:1");

        assert_eq!(place["address"]["value"], json!({ "street": "", "note": "", "tags": [""] }), "{place}");
        assert_eq!(place["payload"]["json"], json!({ "a": {}, "b": "", "c": {} }), "{place}");
        assert_eq!(outcome.warnings, 0, "{:?}", outcome.diagnostics);
    }
}

/// A place two templates describe under one id: as a building with a height, and as a venue with a
/// capacity it observes.
const VENUE: &str = r#"{
    version: "v5",
    entities: {
        building: { id: "urn:ngsi-ld:Place:{{ id }}", type: "Building", height: { value: "{{ height }}", as: "number" } },
        venue: { id: "urn:ngsi-ld:Place:{{ id }}", type: "Venue", capacity: { value: "{{ capacity }}", as: "integer", observedAt: "{{ time }}" } },
    },
}"#;

#[test]
fn an_id_templates_of_different_types_give_is_one_entity_of_every_type_written_to_the_file_of_both_with_a_warning() {
    let records = json!([{ "id": "1", "height": "12.5", "capacity": "300", "time": "2026-03-01T12:00:00Z" }]);
    for outcome in run(VENUE, &records, &["Building", "Venue"], "") {
        let place = entity(&outcome, "urn:ngsi-ld:Place:1");

        assert_eq!(place["type"], json!(["Building", "Venue"]), "{place}");
        assert_eq!((&place["height"]["value"], &place["capacity"]["value"]), (&json!(12.5), &json!(300)), "{place}");
        assert!(
            outcome.files.keys().any(|name| name.ends_with("Building+Venue.json")),
            "{:?}",
            outcome.files.keys()
        );
        let joined = outcome.coded(DiagnosticCode::Resolver(ResolverCode::TypesJoined));
        assert_eq!(joined.len(), 1, "{:?}", outcome.diagnostics);
        assert_eq!(
            joined[0].headline,
            "Entity templates of `Building` and `Venue` gave the same id `urn:ngsi-ld:Place:1`, so one entity is written with the types and data models of each"
        );
        assert_eq!(outcome.warnings, 1, "{:?}", outcome.diagnostics);
    }
}

#[test]
fn a_series_run_folds_the_records_templates_of_different_types_give_one_id_into_one_entity_of_every_type() {
    let records = json!([
        { "id": "1", "height": "12.5", "capacity": "300", "time": "2026-03-01T12:00:00Z" },
        { "id": "1", "height": "12.5", "capacity": "280", "time": "2026-03-01T11:00:00Z" },
    ]);
    for outcome in run(VENUE, &records, &["Building", "Venue"], SERIES_OUTPUT) {
        let place = entity(&outcome, "urn:ngsi-ld:Place:1");
        let mut types: Vec<&str> = place["type"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        types.sort_unstable();

        assert_eq!(types, ["Building", "Venue"], "{place}");
        assert_eq!(outcome.entities.len(), 1, "{:?}", outcome.entities);
        assert_eq!(
            outcome.coded(DiagnosticCode::Resolver(ResolverCode::TypesJoined)).len(),
            1,
            "{:?}",
            outcome.diagnostics
        );
    }
}

/// A sensor reading whose sub-attributes carry qualifiers the record cannot supply.
const QUALIFIED: &str = r#"{
    version: "v5",
    entities: {
        s: {
            id: "urn:ngsi-ld:Sensor:{{ id }}",
            type: "Sensor",
            p: {
                value: 1,
                q: { value: 2, observedAt: "{{ seen }}", unitCode: "{{ unit }}", r: { value: 3, expiresAt: "{{ until }}" } },
                d: { value: 4, datasetId: "{{ dataset }}" },
            },
        },
    },
}"#;

#[test]
fn a_qualifier_a_sub_attribute_loses_is_named_by_the_sub_attribute_s_path() {
    let records = json!([{ "id": "1", "seen": "soon", "unit": "ug/m3x", "until": "later", "dataset": "bad uri" }]);
    for outcome in run(QUALIFIED, &records, &["Sensor"], "") {
        let headline = |code| {
            let coded = outcome.coded(code);
            assert_eq!(coded.len(), 1, "{code} {:?}", outcome.diagnostics);
            coded[0].headline.clone()
        };

        assert_eq!(
            headline(DiagnosticCode::Transform(TransformCode::ObservedAtUnreadable)),
            "Attribute `s.p.q` emitted without `observedAt`: `soon` is not a date-time in any spelling Cassiopeia reads"
        );
        assert_eq!(
            headline(DiagnosticCode::Transform(TransformCode::ExpiresAtUnreadable)),
            "Attribute `s.p.q.r` emitted without `expiresAt`: `later` is not a date-time in any spelling Cassiopeia reads"
        );
        assert_eq!(
            headline(DiagnosticCode::Transform(TransformCode::UnitCodeUnknown)),
            "Attribute `s.p.q` is emitted without `unitCode`: `ug/m3x` is not a UN/CEFACT Recommendation 20 code"
        );
        assert_eq!(
            headline(DiagnosticCode::Extractor(ExtractorCode::DatasetIdNotAUri)),
            "Attribute `s.p.d` dropped where its `datasetId` is `bad uri`, which is not an absolute URI"
        );
        let sensor = entity(&outcome, "urn:ngsi-ld:Sensor:1");
        assert_eq!(
            (&sensor["p"]["value"], &sensor["p"]["q"]["value"], &sensor["p"]["d"]),
            (&json!(1), &json!(2), &Value::Null),
            "{sensor}"
        );
    }
}

/// A sensor whose identifier, owner and dataset are rendered from URI templates.
const SENSOR: &str = r#"{
    version: "v5",
    entities: {
        sensor: {
            id: "urn:ngsi-ld:T:{{ x }}",
            type: "Sensor",
            owner: { type: "Relationship", object: "{{ uri }}" },
            zones: { type: "Relationship", object: ["urn:ngsi-ld:Z:{{ a }}", "urn:ngsi-ld:Z:{{ b }}"] },
            path: { type: "Relationship", object: "https://data.example.org/{{ p | safe }}" },
            amenity: { type: "VocabProperty", vocab: "https://wiki.openstreetmap.org/wiki/Tag:amenity={{ shop }}" },
        },
    },
}"#;

#[test]
fn identifiers_encode_inserted_values_and_keep_whole_uris_as_written() {
    let records = json!([
        { "x": "A 17", "uri": "urn:ngsi-ld:Building:B-12", "a": "1", "p": "a/b", "shop": "ice cream" },
        { "x": "München", "uri": "URN:NGSI-LD:Building:%2f", "a": "1", "b": "2" },
        { "x": "https", "uri": "https://data.example.org/b/12?v=1", "p": "a b" },
        { "x": true },
        { "x": "B", "uri": "B 12" },
    ]);
    for outcome in run(SENSOR, &records, &["Sensor"], r#", representation: "simplified""#) {
        assert_eq!(
            entity_ids(&outcome),
            ["urn:ngsi-ld:T:A%2017", "urn:ngsi-ld:T:B", "urn:ngsi-ld:T:M%C3%BCnchen", "urn:ngsi-ld:T:https"]
        );
        let first = entity(&outcome, "urn:ngsi-ld:T:A%2017");
        assert_eq!(first["owner"], json!("urn:ngsi-ld:Building:B-12"));
        assert_eq!(first["zones"], json!("urn:ngsi-ld:Z:1"));
        assert_eq!(first["path"], json!("https://data.example.org/a/b"));
        assert_eq!(
            first["amenity"],
            json!({ "vocab": "https://wiki.openstreetmap.org/wiki/Tag:amenity=ice%20cream" })
        );
        let second = entity(&outcome, "urn:ngsi-ld:T:M%C3%BCnchen");
        assert_eq!(second["owner"], json!("urn:ngsi-ld:Building:%2F"));
        assert_eq!(second["zones"], json!(["urn:ngsi-ld:Z:1", "urn:ngsi-ld:Z:2"]));
        let third = entity(&outcome, "urn:ngsi-ld:T:https");
        assert_eq!(third["owner"], json!("https://data.example.org/b/12?v=1"));
        assert!(third.get("path").is_none(), "{third}");
        assert!(entity(&outcome, "urn:ngsi-ld:T:B").get("owner").is_none());

        assert_eq!(
            outcome.coded(DiagnosticCode::Expander(ExpanderCode::UriValueNotText)).len(),
            1,
            "{:?}",
            outcome.diagnostics
        );
        assert_eq!(
            outcome.coded(DiagnosticCode::Expander(ExpanderCode::ObjectNotAUri)).len(),
            2,
            "{:?}",
            outcome.diagnostics
        );
    }
}

/// A forecast of two datasets and one whose dataset each record names, with an accuracy of two
/// instances.
const FORECAST: &str = r#"{
    version: "v5",
    entities: {
        forecast: {
            id: "urn:ngsi-ld:Forecast:{{ id }}",
            type: "Forecast",
            temperature: [
                { value: "{{ a }}", datasetId: "urn:ngsi-ld:D:a" },
                { value: "{{ b }}", datasetId: "urn:ngsi-ld:D:b" },
            ],
            wind: { value: "{{ w }}", datasetId: "{{ d }}" },
            pressure: { value: "{{ p }}", accuracy: [{ value: 0.5, datasetId: "urn:ngsi-ld:D:a" }, { value: 0.7, datasetId: "urn:ngsi-ld:D:b" }] },
            humidity: [{ value: "{{ h1 }}", datasetId: "{{ d1 }}" }, { value: "{{ h2 }}", datasetId: "{{ d2 }}" }],
        },
    },
}"#;

#[test]
fn instances_are_written_as_an_array_and_a_missing_dataset_is_the_default_instance() {
    let records = json!([
        { "id": "1", "a": 1, "b": 2, "w": 3, "p": 4, "h1": 5, "h2": 6, "d1": "urn:ngsi-ld:D:x", "d2": "urn:ngsi-ld:D:x" },
        { "id": "2", "w": 3, "d": "" },
        { "id": "3", "w": 3, "d": "@none" },
        { "id": "4", "w": 3, "d": "urn:ngsi-ld:D:z" },
    ]);
    for outcome in run(FORECAST, &records, &["Forecast"], "") {
        let first = entity(&outcome, "urn:ngsi-ld:Forecast:1");
        assert_eq!(
            first["temperature"],
            json!([
                { "type": "Property", "value": 1, "datasetId": "urn:ngsi-ld:D:a" },
                { "type": "Property", "value": 2, "datasetId": "urn:ngsi-ld:D:b" },
            ])
        );
        assert_eq!(first["wind"], json!({ "type": "Property", "value": 3 }));
        assert_eq!(
            first["pressure"]["accuracy"],
            json!([
                { "type": "Property", "value": 0.5, "datasetId": "urn:ngsi-ld:D:a" },
                { "type": "Property", "value": 0.7, "datasetId": "urn:ngsi-ld:D:b" },
            ])
        );
        assert_eq!(first["humidity"], json!([{ "type": "Property", "value": 5, "datasetId": "urn:ngsi-ld:D:x" }]));
        for id in ["urn:ngsi-ld:Forecast:2", "urn:ngsi-ld:Forecast:3"] {
            assert_eq!(entity(&outcome, id)["wind"], json!({ "type": "Property", "value": 3 }), "{id}");
        }
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Forecast:4")["wind"]["datasetId"], "urn:ngsi-ld:D:z");
        assert_eq!(
            outcome.coded(DiagnosticCode::Extractor(ExtractorCode::DatasetIdDuplicate)).len(),
            1,
            "{:?}",
            outcome.diagnostics
        );
    }
}

/// A record whose fields are named after the names a v5 template reserves or v4 gave a meaning,
/// beside a run variable.
const NAMESPACES: &str = r#"{
    version: "v5",
    entities: {
        record: {
            id: "urn:ngsi-ld:Record:{{ id }}",
            type: "Record",
            linked: { value: "{{ this['ids'] }}" },
            whole: { value: "{{ context }}" },
            given: { value: "{{ this['vars'] }}" },
            site: { value: "{{ vars.site }}" },
        },
    },
}"#;

#[test]
fn a_field_named_after_a_namespace_is_read_through_this_context_is_a_field_and_vars_are_the_run_s() {
    let folder = TempDir::new().unwrap();
    let mapping = folder.path().join("records.json5");
    fs::write(&mapping, NAMESPACES).unwrap();
    let data = folder.path().join("records.csv");
    fs::write(&data, "id,ids,context,vars\n1,a field,another field,src\n").unwrap();
    let declared = [format!(
        r#"{{ source: "{}", mapping: "{}", vars: {{ site: "north" }} }}"#,
        data.display(),
        mapping.display()
    )];
    for store in STORES {
        let (ended, outcome) = attempt_inputs_end_to_end(store, &declared, &["Record"]);
        assert!(ended.is_ok(), "{store:?}: {ended:?}");
        let record = entity(&outcome, "urn:ngsi-ld:Record:1");
        assert_eq!(record["linked"]["value"], json!("a field"), "{store:?}");
        assert_eq!(record["whole"]["value"], json!("another field"), "{store:?}");
        assert_eq!(record["given"]["value"], json!("src"), "{store:?}");
        assert_eq!(record["site"]["value"], json!("north"), "{store:?}");
    }
}

/// A stop served by the lines each record lists.
const STOP: &str = r#"{
    version: "v5",
    entities: {
        stop: {
            id: "urn:ngsi-ld:Stop:{{ id }}",
            type: "Stop",
            servedBy: { type: "ListRelationship", objectList: { each: "{{ lines | tokens }}", object: "urn:ngsi-ld:Line:{{ item }}" } },
            splitBy: { type: "ListRelationship", objectList: "{{ joined }}" },
        },
    },
}"#;

#[test]
fn the_objects_of_several_records_are_joined_and_text_is_never_split_implicitly() {
    let records = json!([
        { "id": "s", "lines": "U1 U2", "joined": "urn:ngsi-ld:T:1 urn:ngsi-ld:T:2" },
        { "id": "s", "lines": ["U2", "U3"] },
    ]);
    for outcome in run(STOP, &records, &["Stop"], r#", representation: "simplified""#) {
        let stop = entity(&outcome, "urn:ngsi-ld:Stop:s");
        assert_eq!(stop["servedBy"], json!(["urn:ngsi-ld:Line:U1", "urn:ngsi-ld:Line:U2", "urn:ngsi-ld:Line:U3"]));
        assert!(stop.get("splitBy").is_none(), "{stop}");
        assert_eq!(
            outcome.coded(DiagnosticCode::Expander(ExpanderCode::ObjectNotAUri)).len(),
            1,
            "{:?}",
            outcome.diagnostics
        );
    }
}

/// A forecast of two models, each instance measured by its own sensor, with a relationship whose
/// objects come from a list.
const MEASURED: &str = r#"{
    version: "v5",
    entities: {
        forecast: {
            id: "urn:ngsi-ld:Forecast:{{ id }}",
            type: "Forecast",
            temperature: [
                {
                    value: "{{ a }}",
                    datasetId: "urn:ngsi-ld:D:a",
                    measuredBy: { type: "Relationship", object: "urn:ngsi-ld:Sensor:{{ sa }}" },
                },
                {
                    value: "{{ b }}",
                    datasetId: "urn:ngsi-ld:D:b",
                    measuredBy: { type: "Relationship", object: ["urn:ngsi-ld:Sensor:{{ sb }}", "urn:ngsi-ld:Sensor:{{ sc }}"] },
                },
            ],
            zones: { type: "Relationship", object: ["{{ zones }}", "urn:ngsi-ld:Zone:{{ extra }}"] },
            spot: { type: "GeoProperty", value: { type: "Point", coordinates: ["{{ lon }}", "{{ lat }}"] } },
        },
    },
}"#;

#[test]
fn a_relationship_nested_beneath_an_instance_names_that_instance_s_objects_and_lists_give_one_object_per_item() {
    let records = json!([{
        "id": "1", "a": 1, "b": 2, "sa": "A", "sb": "B", "sc": "C",
        "zones": ["urn:ngsi-ld:Zone:1", "urn:ngsi-ld:Zone:2"], "extra": "3", "lat": "48.2",
    }]);
    for outcome in run(MEASURED, &records, &["Forecast"], r#", representation: "concise""#) {
        let forecast = entity(&outcome, "urn:ngsi-ld:Forecast:1");
        assert_eq!(
            forecast["temperature"],
            json!([
                { "value": 1, "datasetId": "urn:ngsi-ld:D:a", "measuredBy": "urn:ngsi-ld:Sensor:A" },
                { "value": 2, "datasetId": "urn:ngsi-ld:D:b", "measuredBy": { "object": ["urn:ngsi-ld:Sensor:B", "urn:ngsi-ld:Sensor:C"] } },
            ])
        );
        assert_eq!(
            forecast["zones"],
            json!({ "object": ["urn:ngsi-ld:Zone:1", "urn:ngsi-ld:Zone:2", "urn:ngsi-ld:Zone:3"] })
        );
        assert!(forecast.get("spot").is_none(), "{forecast}");
        assert!(
            outcome.coded(DiagnosticCode::Extractor(ExtractorCode::GeometryUnreadable)).is_empty(),
            "{:?}",
            outcome.diagnostics
        );
    }
}
