//! `each` on an attribute declaration run end to end in mapping format v5: one instance per item of
//! a list, each told apart by the `datasetId` it renders (ETSI GS CIM 009 v1.9.1 clause 4.5.5), what
//! each item gives, the warnings an item costs, and the representations the instances are written
//! in.

use crate::{
    end_to_end::{
        harness::RunOutcome,
        mapping_v5::{entity, run},
        mapping_v5_values::assert_silent,
    },
    test_reporter::RecordedDiagnostic,
};
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A mapping format v5 document with one entity template, `station`, of type `Station` named by the
/// record's `id`, whose attributes are the declarations the literals `$attributes` write in order.
macro_rules! station_mapping {
    ($($attributes:expr),+ $(,)?) => {
        concat!(
            r#"{ version: "v5", entities: { station: { id: "urn:ngsi-ld:Station:{{ id }}", type: "Station", "#,
            $($attributes,)+
            " } } }"
        )
    };
}

/// The declaration of the count of each vehicle type, one instance per item of `types`, with the
/// keys the literals `$keys` write after its own.
macro_rules! per_type {
    ($($keys:expr),* $(,)?) => {
        concat!(
            r#"{ each: "{{ types }}", value: "{{ item.n }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}", kind: { type: "Relationship", object: "urn:ngsi-ld:Kind:{{ item.t }}" }"#,
            $(", ", $keys,)*
            " }"
        )
    };
}

/// The issue's mapping `M`: the total count, and one instance of it per vehicle type.
const M: &str = station_mapping!(r#"count: [{ value: "{{ total }}" }, "#, per_type!(), "]");

/// `M` with a third element, which declares the `bike` dataset literally.
const M_LITERAL_BIKE: &str = station_mapping!(
    r#"count: [{ value: "{{ total }}" }, "#,
    per_type!(),
    r#", { value: "{{ extra }}", datasetId: "urn:ngsi-ld:Dataset:bike" }]"#
);

/// `M` with the element with `each` alone as the declaration of `count`.
const M_ALONE: &str = station_mapping!("count: ", per_type!());

/// `M` whose `each` splits a field, which fails over a number.
const M_SPLIT: &str = station_mapping!(
    r#"count: [{ value: "{{ total }}" }, { each: "{{ e | split(pat=',') }}", value: "{{ item.n }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}" }]"#
);

/// `M` whose item value is upper-cased, which fails over a missing field.
const M_UPPER: &str = station_mapping!(
    r#"count: [{ value: "{{ total }}" }, { each: "{{ types }}", value: "{{ item.n | upper }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}" }]"#
);

/// `M` reading each item's value as an integer.
const M_INTEGER: &str = station_mapping!(r#"count: [{ value: "{{ total }}" }, "#, per_type!(r#"as: "integer""#), "]");

/// The count of each item, alone, named by the dataset the item names whole.
const NAMED_DATASETS: &str = station_mapping!(r#"count: { each: "{{ types }}", value: "{{ item.n }}", datasetId: "{{ item.d }}" }"#);

/// The capacity of each vehicle type of a map, by the pairs the `pairs` filter gives.
const CAPACITY: &str =
    station_mapping!(r#"capacity: { each: "{% if m %}{{ m | pairs }}{% endif %}", value: "{{ item[1] }}", datasetId: "urn:ngsi-ld:Dataset:{{ item[0] }}" }"#);

/// The total count, with its breakdown per vehicle type as a sub-attribute of instances.
const BREAKDOWN: &str = station_mapping!(
    r#"count: { value: "{{ total }}", breakdown: { each: "{{ types }}", value: "{{ item.n }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}" } }"#
);

/// The count per vehicle type, each with its parts per part type, an `each` beneath an `each`.
const PARTS: &str = station_mapping!(
    r#"count: { each: "{{ types }}", value: "{{ item.n }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}", parts: { each: "{{ item.parts }}", value: "{{ item.k }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.p }}" } }"#
);

/// The lines serving a station, one `Relationship` instance per line.
const SERVED: &str = station_mapping!(
    r#"served: { type: "Relationship", each: "{{ lines }}", object: "urn:ngsi-ld:Line:{{ item.l }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.l }}" }"#
);

/// One station per item of `stations`, each counting its own items.
const STATIONS: &str = r#"{ version: "v5", entities: { station: {
    each: "{{ stations }}",
    id: "urn:ngsi-ld:S:{{ item.id }}",
    type: "Station",
    count: { each: "{{ item.counts }}", value: "{{ item.n }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}" },
} } }"#;

/// The issue's record `R` with the fields `fields` changed.
fn record(fields: Value) -> Value {
    let mut record = json!({ "id": "s1", "total": 7, "types": [{ "t": "bike", "n": 2 }, { "t": "ebike", "n": 5 }] });
    if let (Some(record), Value::Object(fields)) = (record.as_object_mut(), fields) {
        record.extend(fields);
    }
    record
}

/// What `mapping` writes for `record` on every store.
fn run_one(mapping: &'static str, record: &Value) -> Vec<RunOutcome> {
    run(mapping, &json!([record]), &["Station"], "")
}

/// The instances of the attribute `attribute` of the station `s1`, each its value, or the object of a
/// relationship, and its `datasetId`, `null` for the default instance, in the order they are
/// written.
fn instances(outcome: &RunOutcome, attribute: &str) -> Vec<(Value, Value)> {
    let written = &entity(outcome, "urn:ngsi-ld:Station:s1")[attribute];
    let listed = match written {
        Value::Array(instances) => instances.clone(),
        Value::Null => Vec::new(),
        instance @ (Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => vec![instance.clone()],
    };
    listed
        .iter()
        .map(|instance| {
            let value = instance.get("value").or_else(|| instance.get("object")).cloned().unwrap_or(Value::Null);
            (value, instance.get("datasetId").cloned().unwrap_or(Value::Null))
        })
        .collect()
}

/// The instance of value `value` the dataset `urn:ngsi-ld:Dataset:` followed by `dataset` names.
fn of(value: Value, dataset: &str) -> (Value, Value) {
    (value, json!(format!("urn:ngsi-ld:Dataset:{dataset}")))
}

/// The default instance of value `value`.
fn default_of(value: Value) -> (Value, Value) {
    (value, Value::Null)
}

/// The one diagnostic `outcome` reported, checked to carry `code`.
fn the_only(outcome: &RunOutcome, code: ExtractorCode) -> &RecordedDiagnostic {
    assert_eq!(outcome.codes(), [DiagnosticCode::Extractor(code)], "{:?}", outcome.diagnostics);
    &outcome.diagnostics[0]
}

#[test]
fn the_issue_s_mapping_writes_the_total_then_one_instance_per_item_in_order_in_every_store() {
    for outcome in run_one(M, &record(json!({}))) {
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Station:s1"),
            &json!({
                "id": "urn:ngsi-ld:Station:s1",
                "type": "Station",
                "count": [
                    { "type": "Property", "value": 7 },
                    {
                        "type": "Property",
                        "value": 2,
                        "datasetId": "urn:ngsi-ld:Dataset:bike",
                        "kind": { "type": "Relationship", "object": "urn:ngsi-ld:Kind:bike" }
                    },
                    {
                        "type": "Property",
                        "value": 5,
                        "datasetId": "urn:ngsi-ld:Dataset:ebike",
                        "kind": { "type": "Relationship", "object": "urn:ngsi-ld:Kind:ebike" }
                    }
                ]
            })
        );
        assert_silent(&outcome);
    }
}

#[test]
fn types_missing_null_empty_or_an_empty_text_give_no_item_and_no_warning() {
    for fields in [json!({ "types": null }), json!({ "types": [] }), json!({ "types": "" })] {
        for outcome in run_one(M, &record(fields.clone())) {
            assert_eq!(instances(&outcome, "count"), [default_of(json!(7))], "{fields}");
            assert_silent(&outcome);
        }
    }
    let mut missing = record(json!({}));
    missing.as_object_mut().map(|fields| fields.remove("types"));
    for outcome in run_one(M, &missing) {
        assert_eq!(instances(&outcome, "count"), [default_of(json!(7))]);
        assert_silent(&outcome);
    }
}

#[test]
fn an_object_or_text_reading_as_a_json_array_gives_its_items_and_a_null_item_is_skipped() {
    for types in [
        json!({ "t": "bike", "n": 2 }),
        json!(r#"[{"t":"bike","n":2}]"#),
        json!([null, { "t": "bike", "n": 2 }]),
    ] {
        for outcome in run_one(M, &record(json!({ "types": types }))) {
            assert_eq!(instances(&outcome, "count"), [default_of(json!(7)), of(json!(2), "bike")], "{types}");
            assert_silent(&outcome);
        }
    }
}

#[test]
fn an_item_whose_value_resolves_to_nothing_gives_no_instance_and_zero_or_blank_text_gives_one() {
    let types = json!([
        { "t": "bike" },
        { "t": "ebike", "n": null },
        { "t": "cargo", "n": "" },
        { "t": "scooter", "n": 0 },
        { "t": "tandem", "n": 3 },
    ]);
    for outcome in run_one(M, &record(json!({ "types": types }))) {
        assert_eq!(
            instances(&outcome, "count"),
            [default_of(json!(7)), of(json!(""), "cargo"), of(json!(0), "scooter"), of(json!(3), "tandem")]
        );
        assert_silent(&outcome);
    }
}

#[test]
fn a_later_item_naming_an_earlier_one_s_dataset_is_dropped_as_a_duplicate() {
    let types = json!([{ "t": "bike", "n": 2 }, { "t": "bike", "n": 9 }]);
    for outcome in run_one(M, &record(json!({ "types": types }))) {
        assert_eq!(instances(&outcome, "count"), [default_of(json!(7)), of(json!(2), "bike")]);
        assert!(
            the_only(&outcome, ExtractorCode::DatasetIdDuplicate)
                .headline
                .contains("`urn:ngsi-ld:Dataset:bike`")
        );
    }
}

#[test]
fn an_element_declaring_a_dataset_an_item_already_named_is_dropped_as_a_duplicate() {
    for outcome in run_one(M_LITERAL_BIKE, &record(json!({ "extra": 4 }))) {
        assert_eq!(
            instances(&outcome, "count"),
            [default_of(json!(7)), of(json!(2), "bike"), of(json!(5), "ebike")]
        );
        assert!(
            the_only(&outcome, ExtractorCode::DatasetIdDuplicate)
                .headline
                .contains("`urn:ngsi-ld:Dataset:bike`")
        );
    }
}

#[test]
fn an_each_declared_alone_gives_the_instances_of_its_items_and_no_default_instance() {
    for outcome in run_one(M_ALONE, &record(json!({}))) {
        assert_eq!(instances(&outcome, "count"), [of(json!(2), "bike"), of(json!(5), "ebike")]);
        assert_silent(&outcome);
    }
}

#[test]
fn the_pairs_of_a_map_give_one_instance_each_and_a_record_without_the_map_gives_none() {
    for outcome in run_one(CAPACITY, &json!({ "id": "s1", "m": { "bike": 8, "ebike": 8 } })) {
        assert_eq!(instances(&outcome, "capacity"), [of(json!(8), "bike"), of(json!(8), "ebike")]);
        assert_silent(&outcome);
    }
    for outcome in run_one(CAPACITY, &json!({ "id": "s1" })) {
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Station:s1").get("capacity"), None);
        assert_silent(&outcome);
    }
}

#[test]
fn an_each_that_fails_to_render_costs_its_element_alone_with_a_warning_naming_the_each() {
    for outcome in run_one(M_SPLIT, &json!({ "id": "s1", "total": 7, "e": 7 })) {
        assert_eq!(instances(&outcome, "count"), [default_of(json!(7))]);
        let warning = the_only(&outcome, ExtractorCode::TemplateUnresolvable);
        assert!(warning.headline.contains("`each` of attribute `station.count`"), "{}", warning.headline);
        assert!(
            warning.headline.contains("its `each` gives were left out of attribute `station.count`"),
            "{}",
            warning.headline
        );
    }
}

#[test]
fn a_template_failing_for_one_item_costs_that_item_s_instance_alone_naming_it_by_its_position() {
    let types = json!([{ "t": "bike", "n": "a" }, { "t": "ebike" }]);
    for outcome in run_one(M_UPPER, &record(json!({ "types": types }))) {
        assert_eq!(instances(&outcome, "count"), [default_of(json!(7)), of(json!("A"), "bike")]);
        let warning = the_only(&outcome, ExtractorCode::TemplateUnresolvable);
        assert!(warning.headline.contains("the instance `station.count[2]` was dropped"), "{}", warning.headline);
    }
}

#[test]
fn a_value_the_reading_cannot_use_costs_that_item_s_instance_with_the_reading_s_warning() {
    let types = json!([{ "t": "bike", "n": "x" }, { "t": "ebike", "n": "5" }]);
    for outcome in run_one(M_INTEGER, &record(json!({ "types": types }))) {
        assert_eq!(instances(&outcome, "count"), [default_of(json!(7)), of(json!(5), "ebike")]);
        let warning = the_only(&outcome, ExtractorCode::NumberUnreadable);
        assert!(warning.headline.ends_with("`x` is not an integer"), "{}", warning.headline);
    }
}

#[test]
fn an_entity_of_an_each_counts_the_items_of_its_own_item() {
    let records = json!([{ "stations": [{ "id": "a", "counts": [{ "t": "bike", "n": 2 }] }, { "id": "b", "counts": [] }] }]);
    for outcome in run(STATIONS, &records, &["Station"], "") {
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:S:a")["count"],
            json!([{ "type": "Property", "value": 2, "datasetId": "urn:ngsi-ld:Dataset:bike" }])
        );
        assert_eq!(entity(&outcome, "urn:ngsi-ld:S:b").get("count"), None);
        assert_silent(&outcome);
    }
}

#[test]
fn a_sub_attribute_with_each_gives_the_attribute_one_sub_attribute_instance_per_item() {
    for outcome in run_one(BREAKDOWN, &record(json!({}))) {
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Station:s1")["count"],
            json!({
                "type": "Property",
                "value": 7,
                "breakdown": [
                    { "type": "Property", "value": 2, "datasetId": "urn:ngsi-ld:Dataset:bike" },
                    { "type": "Property", "value": 5, "datasetId": "urn:ngsi-ld:Dataset:ebike" }
                ]
            })
        );
        assert_silent(&outcome);
    }
}

#[test]
fn an_each_beneath_an_each_reads_the_item_of_the_instance_holding_it() {
    let types = json!([{ "t": "bike", "n": 2, "parts": [{ "p": "x", "k": 1 }, { "p": "y", "k": 2 }] }]);
    for outcome in run_one(PARTS, &json!({ "id": "s1", "types": types })) {
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Station:s1")["count"],
            json!([{
                "type": "Property",
                "value": 2,
                "datasetId": "urn:ngsi-ld:Dataset:bike",
                "parts": [
                    { "type": "Property", "value": 1, "datasetId": "urn:ngsi-ld:Dataset:x" },
                    { "type": "Property", "value": 2, "datasetId": "urn:ngsi-ld:Dataset:y" }
                ]
            }])
        );
        assert_silent(&outcome);
    }
}

#[test]
fn a_relationship_with_each_gives_one_relationship_instance_per_item() {
    for outcome in run_one(SERVED, &json!({ "id": "s1", "lines": [{ "l": "L1" }, { "l": "L2" }] })) {
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Station:s1")["served"],
            json!([
                { "type": "Relationship", "object": "urn:ngsi-ld:Line:L1", "datasetId": "urn:ngsi-ld:Dataset:L1" },
                { "type": "Relationship", "object": "urn:ngsi-ld:Line:L2", "datasetId": "urn:ngsi-ld:Dataset:L2" }
            ])
        );
        assert_silent(&outcome);
    }
}

#[test]
fn a_composite_dataset_id_encodes_what_an_item_inserts_as_every_uri_template_does() {
    for outcome in run_one(M, &record(json!({ "types": [{ "t": "A/17", "n": 1 }] }))) {
        let count = &entity(&outcome, "urn:ngsi-ld:Station:s1")["count"];
        assert_eq!(count[1]["datasetId"], json!("urn:ngsi-ld:Dataset:A%2F17"));
        assert_eq!(count[1]["kind"]["object"], json!("urn:ngsi-ld:Kind:A%2F17"));
        assert_silent(&outcome);
    }
}

#[test]
fn an_item_rendering_no_dataset_id_is_the_default_instance_and_a_duplicate_beside_the_total() {
    let types = json!([{ "n": 4 }, { "t": "bike", "n": 2 }]);
    for outcome in run_one(M, &record(json!({ "types": types }))) {
        assert_eq!(instances(&outcome, "count"), [default_of(json!(7)), of(json!(2), "bike")]);
        assert!(the_only(&outcome, ExtractorCode::DatasetIdDuplicate).headline.contains("`@none`"));
    }
    for outcome in run_one(M_ALONE, &record(json!({ "types": types }))) {
        assert_eq!(instances(&outcome, "count"), [default_of(json!(4)), of(json!(2), "bike")]);
        assert_silent(&outcome);
    }
}

#[test]
fn an_item_naming_text_that_is_no_uri_is_dropped_and_none_names_the_default_instance() {
    let types = json!([
        { "d": "urn:ngsi-ld:Dataset:a", "n": 1 },
        { "d": "gfs model", "n": 2 },
        { "d": "datasets/gfs", "n": 3 },
        { "d": "@none", "n": 4 },
    ]);
    for outcome in run_one(NAMED_DATASETS, &json!({ "id": "s1", "types": types })) {
        assert_eq!(instances(&outcome, "count"), [of(json!(1), "a"), default_of(json!(4))]);
        let warning = the_only(&outcome, ExtractorCode::DatasetIdNotAUri);
        assert!(warning.headline.contains("`gfs model`"), "{}", warning.headline);
        assert_eq!(warning.occurrences, 2);
    }
}

#[test]
fn an_item_whose_dataset_id_holds_a_comma_is_dropped_with_a_warning_naming_it() {
    let named = json!([{ "d": "urn:ngsi-ld:Dataset:a,b", "n": 1 }, { "d": "urn:ngsi-ld:Dataset:c", "n": 2 }]);
    for outcome in run_one(NAMED_DATASETS, &json!({ "id": "s1", "types": named })) {
        assert_eq!(instances(&outcome, "count"), [of(json!(2), "c")]);
        assert!(
            the_only(&outcome, ExtractorCode::DatasetIdHasComma)
                .headline
                .contains("`urn:ngsi-ld:Dataset:a,b`")
        );
    }
    for outcome in run_one(M_ALONE, &record(json!({ "types": [{ "t": "a,b", "n": 1 }, { "t": "c", "n": 2 }] }))) {
        assert_eq!(instances(&outcome, "count"), [of(json!(2), "c")]);
        assert!(
            the_only(&outcome, ExtractorCode::DatasetIdHasComma)
                .headline
                .contains("`urn:ngsi-ld:Dataset:a,b`")
        );
    }
}

#[test]
fn two_spellings_of_one_urn_are_one_dataset_and_the_later_item_is_a_duplicate() {
    let named = json!([{ "d": "URN:NGSI-LD:Dataset:bike", "n": 1 }, { "d": "urn:ngsi-ld:Dataset:bike", "n": 2 }]);
    for outcome in run_one(NAMED_DATASETS, &json!({ "id": "s1", "types": named })) {
        assert_eq!(instances(&outcome, "count"), [of(json!(1), "bike")]);
        the_only(&outcome, ExtractorCode::DatasetIdDuplicate);
    }
}

/// `M` declared by hand: the same three instances as the elements of an array, with literal
/// `datasetId`s.
const M_BY_HAND: &str = station_mapping!(
    r#"count: [
        { value: "{{ total }}" },
        { value: 2, datasetId: "urn:ngsi-ld:Dataset:bike", kind: { type: "Relationship", object: "urn:ngsi-ld:Kind:bike" } },
        { value: 5, datasetId: "urn:ngsi-ld:Dataset:ebike", kind: { type: "Relationship", object: "urn:ngsi-ld:Kind:ebike" } },
    ]"#
);

#[test]
fn the_instances_of_items_are_written_as_the_same_instances_declared_by_hand_in_every_representation() {
    for representation in [r#", representation: "concise""#, r#", representation: "simplified""#] {
        let records = json!([record(json!({}))]);
        let by_items = run(M, &records, &["Station"], representation);
        let by_hand = run(M_BY_HAND, &records, &["Station"], representation);
        for (items, hand) in by_items.iter().zip(&by_hand) {
            assert_eq!(items.entities, hand.entities, "{representation}");
            assert_silent(items);
        }
    }
}
