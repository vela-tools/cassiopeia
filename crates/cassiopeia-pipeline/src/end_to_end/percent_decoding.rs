//! The `percent_decode` filter run end to end in mapping format v5: the text it gives a `Property`,
//! and what text that does not decode to UTF-8 costs.

use crate::end_to_end::{
    harness::SIMPLIFIED,
    mapping_v5::{entity, run},
};
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode};
use pretty_assertions::assert_eq;
use serde_json::json;

/// A device per record, named by its `id`, whose `name` is its `name` percent-decoded.
const DEVICE: &str = r#"{
    version: "v5",
    entities: {
        device: {
            id: "urn:ngsi-ld:Device:{{ id }}",
            type: "Device",
            name: { value: "{{ name | percent_decode }}" },
        },
    },
}"#;

#[test]
fn a_percent_encoded_name_is_written_decoded() {
    let records = json!([{ "id": "d-17", "name": "Sensor%20%3CA%3E" }]);

    for outcome in run(DEVICE, &records, &["Device"], SIMPLIFIED) {
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Device:d-17"),
            &json!({ "id": "urn:ngsi-ld:Device:d-17", "type": "Device", "name": "Sensor <A>" })
        );
        assert_eq!(outcome.warnings, 0, "{:?}", outcome.diagnostics);
    }
}

#[test]
fn a_name_whose_bytes_are_no_utf_8_drops_the_attribute_as_a_template_failure_naming_the_filter() {
    let records = json!([{ "id": "d-18", "name": "%FF" }]);

    for outcome in run(DEVICE, &records, &["Device"], SIMPLIFIED) {
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Device:d-18").get("name"), None);
        assert_eq!(
            outcome.codes(),
            [DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable)],
            "{:?}",
            outcome.diagnostics
        );
        assert_eq!(
            outcome.coded(DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable))[0].causes,
            [
                "`{{ name | percent_decode }}` could not decode the value it was given",
                "`%FF` decodes to bytes that are no UTF-8",
            ]
        );
    }
}
