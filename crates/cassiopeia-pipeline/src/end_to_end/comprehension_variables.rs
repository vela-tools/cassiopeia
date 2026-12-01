//! The names a list comprehension binds, run end to end in a mapping format v5 document: each is
//! the template's own variable, so a record field of that name is never read in its place, `item`
//! outside `each` reads no item, `ids` in an `each` reads no identifier, and a template that fails
//! names the field the record lacks, never the variable.

use crate::end_to_end::{
    harness::entity_ids,
    mapping_v5::{entity, run},
    mapping_v5_values::assert_silent,
};
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode};
use pretty_assertions::assert_eq;
use serde_json::json;

/// A depot listing the `x` of each of its `rows` twice, through a comprehension binding `h` and one
/// binding `item`.
const DEPOT: &str = r#"{
    version: "v5",
    entities: {
        depot: {
            id: "urn:ngsi-ld:Depot:{{ id }}",
            type: "Depot",
            hours: { value: "{{ [ h.x for h in rows ] }}" },
            codes: { value: "{{ [ item.x for item in rows ] }}" },
        },
    },
}"#;

#[test]
fn a_comprehension_reads_its_own_variable_beside_record_fields_named_h_and_item() {
    let records = json!([{ "id": "1", "rows": [{ "x": 1 }, { "x": 2 }], "h": { "x": 9 }, "item": { "x": 9 } }]);

    for outcome in run(DEPOT, &records, &["Depot"], "") {
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Depot:1"),
            &json!({
                "id": "urn:ngsi-ld:Depot:1",
                "type": "Depot",
                "hours": { "type": "Property", "value": [1, 2] },
                "codes": { "type": "Property", "value": [1, 2] },
            })
        );
        assert_silent(&outcome);
    }
}

#[test]
fn a_comprehension_over_a_missing_list_is_dropped_naming_the_list_and_never_the_variable() {
    let records = json!([{ "id": "1", "h": { "x": 9 }, "item": { "x": 9 } }]);

    for outcome in run(DEPOT, &records, &["Depot"], "") {
        let depot = entity(&outcome, "urn:ngsi-ld:Depot:1");
        assert!(depot.get("hours").is_none() && depot.get("codes").is_none(), "{depot}");
        let failed = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable));
        assert_eq!(failed.len(), 2, "{:?}", outcome.diagnostics);
        for diagnostic in failed {
            let rendered = diagnostic.rendered.join("\n");
            assert!(rendered.contains("reads `rows`, which this record does not have"), "{rendered}");
            assert!(!rendered.contains("reads `h`") && !rendered.contains("reads `item`"), "{rendered}");
        }
    }
}

/// One entity per `x` of the record's `rows`, listed through a comprehension binding `ids` in the
/// `each`, where `ids` is otherwise refused.
const ROW_ENTITIES: &str = r#"{
    version: "v5",
    entities: {
        row: {
            each: "{{ [ ids.x for ids in rows ] }}",
            id: "urn:ngsi-ld:T:{{ item }}",
            type: "T",
            position: { value: "{{ item }}" },
        },
    },
}"#;

#[test]
fn an_each_binding_ids_in_a_comprehension_gives_one_entity_per_item() {
    let records = json!([{ "rows": [{ "x": 1 }, { "x": 2 }], "ids": { "x": 9 } }]);

    for outcome in run(ROW_ENTITIES, &records, &["T"], "") {
        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:T:1", "urn:ngsi-ld:T:2"]);
        assert_eq!(entity(&outcome, "urn:ngsi-ld:T:2")["position"], json!({ "type": "Property", "value": 2 }));
        assert_silent(&outcome);
    }
}
