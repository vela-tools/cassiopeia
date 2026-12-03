//! The value table of mapping format v5 run end to end: what each declaration writes for the records
//! the table names, and the diagnostic a value it cannot write is dropped with.

use crate::{
    end_to_end::{
        harness::RunOutcome,
        mapping_v5::{entity, run},
    },
    test_reporter::RecordedDiagnostic,
};
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode, geometry_code::GeometryCode};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A mapping format v5 document with one entity template, `probe`, of type `Probe` named by the
/// record's `id`, whose attributes are the declarations the literal `$attributes` writes.
macro_rules! probe_mapping {
    ($attributes:literal) => {
        concat!(
            r#"{ version: "v5", entities: { probe: { id: "urn:ngsi-ld:Probe:{{ id }}", type: "Probe", "#,
            $attributes,
            " } } }"
        )
    };
}

/// The identifier every record of this module gives its probe.
const PROBE_ID: &str = "urn:ngsi-ld:Probe:1";

/// What `mapping` writes, on every store, for the one record `fields` completed with the probe's
/// `id`.
fn run_probe(mapping: &'static str, mut fields: Value) -> Vec<RunOutcome> {
    fields["id"] = json!("1");
    run(mapping, &json!([fields]), &["Probe"], "")
}

/// The probe `outcome` wrote.
fn probe(outcome: &RunOutcome) -> &Value {
    entity(outcome, PROBE_ID)
}

/// The one diagnostic `outcome` reported, checked to be the only one, to be a warning counted once
/// and to carry `code`.
pub(crate) fn the_only_warning(outcome: &RunOutcome, code: DiagnosticCode) -> &RecordedDiagnostic {
    assert_eq!(outcome.codes(), [code], "{:?}", outcome.diagnostics);
    assert_eq!(outcome.warnings, 1, "{:?}", outcome.diagnostics);
    let reported = &outcome.diagnostics[0];
    assert_eq!(reported.occurrences, 1, "{reported:?}");
    reported
}

/// The one diagnostic `outcome` reported (see [`the_only_warning`]), checked to have cost the probe
/// its attribute `attribute` altogether.
fn the_warning_of_a_dropped<'outcome>(outcome: &'outcome RunOutcome, attribute: &str, code: DiagnosticCode) -> &'outcome RecordedDiagnostic {
    let written = probe(outcome);
    assert!(written.get(attribute).is_none(), "{attribute} written in {written}");
    the_only_warning(outcome, code)
}

/// Checks that `outcome` reported nothing at all.
pub(crate) fn assert_silent(outcome: &RunOutcome) {
    assert!(outcome.diagnostics.is_empty(), "{:?}", outcome.diagnostics);
    assert_eq!(outcome.warnings, 0, "{:?}", outcome.diagnostics);
}

#[test]
fn a_whole_value_resolving_to_empty_text_is_written_as_empty_text_without_a_warning() {
    const MAPPING: &str = probe_mapping!(r#"whole: { value: "{{ o }}" }"#);

    for outcome in run_probe(MAPPING, json!({ "o": "" })) {
        assert_eq!(probe(&outcome)["whole"], json!({ "type": "Property", "value": "" }));
        assert_silent(&outcome);
    }
}

#[test]
fn a_point_with_a_latitude_outside_wgs_84_is_dropped_with_the_code_of_a_position_out_of_range() {
    const MAPPING: &str = probe_mapping!(r#"spot: { type: "GeoProperty", value: { type: "Point", coordinates: ["{{ lon }}", "{{ lat }}"] } }"#);

    for outcome in run_probe(MAPPING, json!({ "lon": "16.37", "lat": "91" })) {
        let refused = the_warning_of_a_dropped(&outcome, "spot", DiagnosticCode::Geometry(GeometryCode::CoordinatesOutOfRange));

        assert!(
            refused
                .headline
                .starts_with("Attribute `probe.spot` dropped: the position `[16.37, 91]` at `coordinates` has a latitude outside WGS 84;"),
            "{}",
            refused.headline
        );
    }
}

#[test]
fn a_point_with_a_longitude_that_is_no_number_is_dropped_with_the_code_of_an_unreadable_geometry() {
    const MAPPING: &str = probe_mapping!(r#"spot: { type: "GeoProperty", value: { type: "Point", coordinates: ["{{ lon }}", "{{ lat }}"] } }"#);

    for outcome in run_probe(MAPPING, json!({ "lon": "x", "lat": "48.2" })) {
        let refused = the_warning_of_a_dropped(&outcome, "spot", DiagnosticCode::Extractor(ExtractorCode::GeometryUnreadable));

        assert!(
            refused.headline.starts_with("Attribute `probe.spot` dropped: `") && refused.headline.ends_with("` is not a GeoJSON geometry"),
            "{}",
            refused.headline
        );
    }
}

#[test]
fn a_geometry_declared_as_a_multi_point_wraps_a_point_and_one_declared_as_a_polygon_keeps_the_largest_of_two() {
    const MAPPING: &str = probe_mapping!(
        r#"
        multi: { type: "GeoProperty", value: "{{ point }}", geometry: { type: "MultiPoint" } },
        largest: { type: "GeoProperty", value: "{{ areas }}", geometry: { type: "Polygon", convert: "largest" } },
        "#
    );
    let fields = json!({
        "point": { "type": "Point", "coordinates": [16.5, 48.5] },
        "areas": {
            "type": "MultiPolygon",
            "coordinates": [
                [[[16.1, 48.1], [16.2, 48.1], [16.2, 48.2], [16.1, 48.2], [16.1, 48.1]]],
                [[[16.5, 48.5], [16.9, 48.5], [16.9, 48.9], [16.5, 48.9], [16.5, 48.5]]],
            ],
        },
    });

    for outcome in run_probe(MAPPING, fields) {
        let written = probe(&outcome);

        assert_eq!(
            written["multi"],
            json!({ "type": "GeoProperty", "value": { "type": "MultiPoint", "coordinates": [[16.5, 48.5]] } })
        );
        assert_eq!(
            written["largest"],
            json!({
                "type": "GeoProperty",
                "value": { "type": "Polygon", "coordinates": [[[16.5, 48.5], [16.9, 48.5], [16.9, 48.9], [16.5, 48.9], [16.5, 48.5]]] },
            })
        );
        assert_silent(&outcome);
    }
}

#[test]
fn a_language_map_entry_holding_a_string_array_is_written_as_it_is() {
    const MAPPING: &str = probe_mapping!(r#"label: { type: "LanguageProperty", languageMap: { en: "{{ en }}", fr: "{{ fr }}" } }"#);

    for outcome in run_probe(MAPPING, json!({ "en": ["a", "b"] })) {
        assert_eq!(
            probe(&outcome)["label"],
            json!({ "type": "LanguageProperty", "languageMap": { "en": ["a", "b"] } })
        );
        assert_silent(&outcome);
    }
}

#[test]
fn a_language_map_entry_holding_a_number_is_left_out_with_a_warning_naming_the_entry() {
    const MAPPING: &str = probe_mapping!(r#"label: { type: "LanguageProperty", languageMap: { en: "{{ en }}", fr: "{{ fr }}" } }"#);
    const HEADLINE: &str = "Attribute `probe.label` written without its `en` entry: `5` is not a language map of text keyed by language tag";
    let misshapen = DiagnosticCode::Extractor(ExtractorCode::LanguageMapMisshapen);

    for outcome in run_probe(MAPPING, json!({ "en": 5, "fr": "Place" })) {
        assert_eq!(
            probe(&outcome)["label"],
            json!({ "type": "LanguageProperty", "languageMap": { "fr": "Place" } })
        );
        assert_eq!(the_only_warning(&outcome, misshapen).headline, HEADLINE);
    }
    for outcome in run_probe(MAPPING, json!({ "en": 5 })) {
        assert_eq!(the_warning_of_a_dropped(&outcome, "label", misshapen).headline, HEADLINE);
    }
}

#[test]
fn a_value_list_reads_an_array_as_it_is_array_text_as_its_array_and_other_text_as_its_one_item() {
    const MAPPING: &str = probe_mapping!(r#"codes: { type: "ListProperty", valueList: "{{ l }}" }"#);

    for (source, items) in [
        (json!([1, 7, 15]), json!([1, 7, 15])),
        (json!("[1,7,15]"), json!([1, 7, 15])),
        (json!("x"), json!(["x"])),
    ] {
        for outcome in run_probe(MAPPING, json!({ "l": source })) {
            assert_eq!(probe(&outcome)["codes"], json!({ "type": "ListProperty", "valueList": items }), "{source}");
            assert_silent(&outcome);
        }
    }
}

#[test]
fn a_value_list_holding_a_null_is_written_without_it_with_a_warning_naming_the_attribute() {
    const MAPPING: &str = probe_mapping!(r#"codes: { type: "ListProperty", valueList: "{{ l }}" }"#);

    for outcome in run_probe(MAPPING, json!({ "l": ["a", null, "b"] })) {
        assert_eq!(probe(&outcome)["codes"], json!({ "type": "ListProperty", "valueList": ["a", "b"] }));
        let dropped = the_only_warning(&outcome, DiagnosticCode::Extractor(ExtractorCode::NullDropped));
        assert_eq!(
            dropped.headline,
            "Attribute `probe.codes` was written without its null array items, which NGSI-LD does not allow"
        );
    }
}

#[test]
fn a_value_list_read_as_integers_is_dropped_with_a_warning_quoting_the_item_it_could_not_read() {
    const MAPPING: &str = probe_mapping!(r#"codes: { type: "ListProperty", valueList: "{{ l }}", as: "integer" }"#);

    for outcome in run_probe(MAPPING, json!({ "l": ["1", "x"] })) {
        let refused = the_warning_of_a_dropped(&outcome, "codes", DiagnosticCode::Extractor(ExtractorCode::NumberUnreadable));

        assert_eq!(refused.headline, "Attribute `probe.codes` dropped: `x` is not an integer");
    }
}

#[test]
fn a_json_payload_is_read_from_its_text_and_keeps_the_nulls_it_holds() {
    const MAPPING: &str = probe_mapping!(r#"payload: { type: "JsonProperty", json: "{{ j }}" }"#);

    for (source, payload) in [(json!(r#"{"no2":3}"#), json!({ "no2": 3 })), (json!({ "a": null }), json!({ "a": null }))] {
        for outcome in run_probe(MAPPING, json!({ "j": source })) {
            assert_eq!(probe(&outcome)["payload"], json!({ "type": "JsonProperty", "json": payload }), "{source}");
            assert_silent(&outcome);
        }
    }
}

#[test]
fn a_json_payload_that_is_no_object_is_dropped_with_the_code_of_a_misshapen_payload() {
    const MAPPING: &str = probe_mapping!(r#"payload: { type: "JsonProperty", json: "{{ j }}" }"#);

    for outcome in run_probe(MAPPING, json!({ "j": "12.5" })) {
        let refused = the_warning_of_a_dropped(&outcome, "payload", DiagnosticCode::Extractor(ExtractorCode::JsonPayloadMisshapen));

        assert_eq!(
            refused.headline,
            "Attribute `probe.payload` dropped: a JsonProperty's `json` is a JSON object or an array of objects, not a number"
        );
    }
}

#[test]
fn a_json_payload_whose_text_is_no_json_is_dropped_with_the_code_of_an_unreadable_text() {
    const MAPPING: &str = probe_mapping!(r#"payload: { type: "JsonProperty", json: "{{ j }}" }"#);

    for outcome in run_probe(MAPPING, json!({ "j": "{oops" })) {
        let refused = the_warning_of_a_dropped(&outcome, "payload", DiagnosticCode::Extractor(ExtractorCode::JsonTextUnreadable));

        assert_eq!(refused.headline, "Attribute `probe.payload` dropped: `{oops` is not JSON");
    }
}

#[test]
fn a_date_time_value_type_reads_a_spelling_with_an_offset_and_an_epoch_number_as_the_instant_in_utc() {
    const MAPPING: &str = probe_mapping!(r#"due: { value: "{{ s }}", valueType: "DateTime" }"#);

    for (source, instant) in [
        (json!("2026-03-01T12:04:35+01:00"), "2026-03-01T11:04:35Z"),
        (json!(1_775_253_620), "2026-04-03T22:00:20Z"),
    ] {
        for outcome in run_probe(MAPPING, json!({ "s": source })) {
            assert_eq!(
                probe(&outcome)["due"],
                json!({ "type": "Property", "value": instant, "valueType": "DateTime" }),
                "{source}"
            );
            assert_silent(&outcome);
        }
    }
}

#[test]
fn a_date_time_value_type_drops_a_spelling_no_instant_reads_from_with_a_warning_quoting_it() {
    const MAPPING: &str = probe_mapping!(r#"due: { value: "{{ s }}", valueType: "DateTime" }"#);

    for outcome in run_probe(MAPPING, json!({ "s": "2026-03" })) {
        let refused = the_warning_of_a_dropped(&outcome, "due", DiagnosticCode::Extractor(ExtractorCode::TimestampUnreadable));

        assert_eq!(
            refused.headline,
            "Attribute `probe.due` dropped: `2026-03` is not a date-time in any spelling Cassiopeia reads"
        );
    }
}

#[test]
fn a_date_value_type_reads_a_day_first_date_and_a_time_value_type_reads_the_time_of_an_instant() {
    const MAPPING: &str = probe_mapping!(
        r#"
        day: { value: "{{ d }}", valueType: "Date" },
        clock: { value: "{{ t }}", valueType: "Time" },
        "#
    );

    for outcome in run_probe(MAPPING, json!({ "d": "01/03/2026", "t": "2026-03-01T11:04:35Z" })) {
        let written = probe(&outcome);

        assert_eq!(written["day"], json!({ "type": "Property", "value": "2026-03-01", "valueType": "Date" }));
        assert_eq!(written["clock"], json!({ "type": "Property", "value": "11:04:35Z", "valueType": "Time" }));
        assert_silent(&outcome);
    }
}
