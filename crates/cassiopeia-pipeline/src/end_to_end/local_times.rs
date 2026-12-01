//! A CSV source writing its times in local time, as Vienna's air-quality table does: `06.11.2026,
//! 22:30` in Vienna time, midnight written as `24:00` of the day before. The input states the zone as
//! `dialect.timezone`, which every reader of a time without one reads it in, and a template may
//! state its own.

use crate::end_to_end::{
    harness::{RunOutcome, RunSchemas, STORES, attempt_declared_end_to_end},
    mapping_v5::entity,
};
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, transform_code::TransformCode};
use pretty_assertions::assert_eq;
use serde_json::json;
use std::fs;
use temp_dir::TempDir;

/// Three stations in the table's shape: its own spelling of each nitrogen dioxide reading's time,
/// and a temperature reading's time in the spellings Cassiopeia reads without a format, all in
/// Vienna time.
const TABLE: &str = "\
Station;NO2;Zeit-NO2 MESZ;Temp;Zeit-Temp MESZ
STEF;12.5;06.11.2026, 22:30;9.5;2026-11-06 22:30:00
TAB;7.5;06.11.2026, 24:00;8.5;2026-07-06 22:30:00
AKA;3.5;06.11.2026, 24:30;7.5;2026-11-06T22:30
";

/// Each reading observed at the time the table writes beside it: the nitrogen dioxide time in the
/// table's own format, the temperature time as it is, a `DateTime` value read from it, and the same
/// time read as UTC by a template stating that zone.
const AIR_QUALITY: &str = r#"{
    version: "v5",
    entities: {
        station: {
            id: "urn:ngsi-ld:AirQualityObserved:{{ this['Station'] }}",
            type: "AirQualityObserved",
            no2: {
                value: "{{ this['NO2'] }}",
                as: "number",
                observedAt: "{{ this['Zeit-NO2 MESZ'] | as_datetime(format='%d.%m.%Y, %H:%M') }}",
            },
            temperature: { value: "{{ this['Temp'] }}", as: "number", observedAt: "{{ this['Zeit-Temp MESZ'] }}" },
            dateObserved: { value: "{{ this['Zeit-Temp MESZ'] }}", valueType: "DateTime" },
            readAsUtc: { value: "{{ this['Zeit-Temp MESZ'] | as_datetime(timezone='UTC') }}" },
        },
    },
}"#;

/// Runs the table through the mapping on every store, the input stating that it writes its times in
/// Vienna time, writing concise entities.
fn runs() -> Vec<RunOutcome> {
    let files = TempDir::new().unwrap();
    let (table, mapping) = (files.path().join("air-quality.csv"), files.path().join("air-quality.json5"));
    fs::write(&table, TABLE).unwrap();
    fs::write(&mapping, AIR_QUALITY).unwrap();
    let declared = format!(
        r#"{{ source: "{}", mapping: "{}", format: "csv", dialect: {{ delimiter: ";", timezone: "Europe/Vienna" }} }}"#,
        table.display(),
        mapping.display()
    );

    STORES
        .into_iter()
        .map(|store| {
            let (result, outcome) = attempt_declared_end_to_end(
                store,
                &declared,
                &RunSchemas::Permissive(&["AirQualityObserved"]),
                r#", representation: "concise""#,
            );
            result.unwrap();
            outcome
        })
        .collect()
}

#[test]
fn a_local_time_is_written_in_utc_through_the_zone_the_input_states() {
    for outcome in runs() {
        let stef = entity(&outcome, "urn:ngsi-ld:AirQualityObserved:STEF");
        let tab = entity(&outcome, "urn:ngsi-ld:AirQualityObserved:TAB");
        let aka = entity(&outcome, "urn:ngsi-ld:AirQualityObserved:AKA");

        assert_eq!(stef["no2"], json!({ "value": 12.5, "observedAt": "2026-11-06T21:30:00Z" }), "{stef}");
        assert_eq!(tab["no2"], json!({ "value": 7.5, "observedAt": "2026-11-06T23:00:00Z" }), "{tab}");
        assert_eq!(aka["no2"], json!(3.5), "{aka}");

        assert_eq!(stef["temperature"], json!({ "value": 9.5, "observedAt": "2026-11-06T21:30:00Z" }), "{stef}");
        assert_eq!(tab["temperature"], json!({ "value": 8.5, "observedAt": "2026-07-06T20:30:00Z" }), "{tab}");
        assert_eq!(aka["temperature"], json!({ "value": 7.5, "observedAt": "2026-11-06T21:30:00Z" }), "{aka}");
    }
}

#[test]
fn a_value_read_as_a_date_time_reads_in_the_input_zone_and_a_template_stating_utc_in_utc() {
    for outcome in runs() {
        let stef = entity(&outcome, "urn:ngsi-ld:AirQualityObserved:STEF");

        assert_eq!(
            stef["dateObserved"],
            json!({ "value": "2026-11-06T21:30:00Z", "valueType": "DateTime" }),
            "{stef}"
        );
        assert_eq!(stef["readAsUtc"], json!("2026-11-06T22:30:00Z"), "{stef}");
    }
}

#[test]
fn a_time_past_the_end_of_its_day_costs_the_reading_its_observed_at_alone() {
    for outcome in runs() {
        let unreadable = outcome.coded(DiagnosticCode::Transform(TransformCode::ObservedAtUnreadable));

        assert_eq!(unreadable.len(), 1, "{:?}", outcome.diagnostics);
        assert_eq!(
            unreadable[0].headline,
            "Attribute `station.no2` emitted without `observedAt`: `06.11.2026, 24:30` is not a date-time in any spelling Cassiopeia reads"
        );
    }
}
