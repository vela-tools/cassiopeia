use crate::end_to_end::{
    harness::{RunBinding, RunInput, RunOutcome, STORES, entity_ids, run_csv_end_to_end, run_end_to_end},
    mapping_format_deprecation::V4_DEPRECATION,
};
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A counter whose count is read as an integer, beside a name that is always text.
const COUNTER: &str = r#"{
    version: "v4",
    dataModel: "Counter",
    identity: { entityName: "{{ id }}" },
    attributes: {
        name: { source: "{{ name }}" },
        count: { source: "{{ count }}", transformation: "integer" },
    },
}"#;

/// The written entity whose `id` is `id`.
fn entity<'a>(entities: &'a [Value], id: &str) -> &'a Value {
    entities
        .iter()
        .find(|entity| entity["id"] == id)
        .unwrap_or_else(|| panic!("no entity {id} among {entities:?}"))
}

#[test]
fn an_unreadable_integer_is_dropped_with_a_warning_naming_the_attribute_and_the_value() {
    for store in STORES {
        let outcome = run_end_to_end(
            store,
            &[RunInput {
                binding: RunBinding::Mapping(COUNTER),
                records: json!([
                    { "id": "a", "name": "north gate", "count": "abc" },
                    { "id": "b", "name": "south gate", "count": " 12 " },
                ]),
            }],
            &["Counter"],
            "",
        );

        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:Counter:a", "urn:ngsi-ld:Counter:b"], "{store:?}");
        let north = entity(&outcome.entities, "urn:ngsi-ld:Counter:a");
        let south = entity(&outcome.entities, "urn:ngsi-ld:Counter:b");
        assert!(north.get("count").is_none(), "{store:?}: {north:?}");
        assert_eq!(north["name"]["value"], "north gate", "{store:?}");
        assert_eq!(south["count"]["value"], 12, "{store:?}");
        let unreadable = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::NumberUnreadable));
        assert_eq!(unreadable.len(), 1, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(unreadable[0].headline, "Attribute `count` dropped: `abc` is not an integer", "{store:?}");
        assert_eq!(unreadable[0].occurrences, 1, "{store:?}");
        assert_eq!(outcome.warnings, 1 + V4_DEPRECATION, "{store:?}");
    }
}

/// A museum whose name is one object of text keyed by language tag, read with no transformation.
const MUSEUM: &str = r#"{
    version: "v4",
    dataModel: "Museum",
    identity: { entityName: "{{ id }}" },
    attributes: {
        name: { type: "LanguageProperty", source: "{{ name }}" },
    },
}"#;

#[test]
fn a_language_property_with_one_source_reads_its_map_by_default() {
    for store in STORES {
        let outcome = run_end_to_end(
            store,
            &[RunInput {
                binding: RunBinding::Mapping(MUSEUM),
                records: json!([
                    { "id": "louvre", "name": { "fr": "Musée du Louvre", "en": "Louvre Museum" } },
                    { "id": "rijks", "name": r#"{"nl":"Rijksmuseum"}"# },
                ]),
            }],
            &["Museum"],
            "",
        );

        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:Museum:louvre", "urn:ngsi-ld:Museum:rijks"], "{store:?}");
        let louvre = entity(&outcome.entities, "urn:ngsi-ld:Museum:louvre");
        let rijks = entity(&outcome.entities, "urn:ngsi-ld:Museum:rijks");
        assert_eq!(louvre["name"]["type"], "LanguageProperty", "{store:?}: {louvre:?}");
        assert_eq!(
            louvre["name"]["languageMap"],
            json!({ "fr": "Musée du Louvre", "en": "Louvre Museum" }),
            "{store:?}"
        );
        assert_eq!(rijks["name"]["languageMap"], json!({ "nl": "Rijksmuseum" }), "{store:?}");
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}

/// A device whose parameters are read as one object, kept raw as a `JsonProperty` and admitted as a
/// `Property`, beside a payload a `JsonProperty` assembles from nested `mappings`.
const DEVICE: &str = r#"{
    version: "v4",
    dataModel: "Device",
    identity: { entityName: "{{ id }}" },
    attributes: {
        raw: { type: "JsonProperty", source: "{{ params }}", transformation: "object" },
        params: { source: "{{ params }}", transformation: "object" },
        payload: { type: "JsonProperty", mappings: { info: { source: "{{ info }}", transformation: "object" } } },
    },
}"#;

/// Runs the device mapping over the records `records` builds against every store, handing each
/// outcome to `check`.
fn run_devices(records: impl Fn() -> Value, check: impl Fn(&str, &RunOutcome)) {
    for store in STORES {
        let outcome = run_end_to_end(
            store,
            &[RunInput {
                binding: RunBinding::Mapping(DEVICE),
                records: records(),
            }],
            &["Device"],
            "",
        );

        check(&format!("{store:?}"), &outcome);
    }
}

#[test]
fn a_json_property_under_object_keeps_the_nulls_its_source_holds() {
    run_devices(
        || json!([{ "id": "a", "params": { "maybe": null, "k": 1 } }]),
        |store, outcome| {
            let device = entity(&outcome.entities, "urn:ngsi-ld:Device:a");

            assert_eq!(device["raw"]["type"], "JsonProperty", "{store}: {device:?}");
            assert_eq!(device["raw"]["json"], json!({ "maybe": null, "k": 1 }), "{store}");
            assert_eq!(device["params"]["value"], json!({ "k": 1 }), "{store}");
            assert_eq!(outcome.coded(DiagnosticCode::Extractor(ExtractorCode::NullDropped)).len(), 1, "{store}");
            assert_eq!(outcome.warnings, 1 + V4_DEPRECATION, "{store}: {:?}", outcome.diagnostics);
        },
    );
}

#[test]
fn a_property_whose_object_holds_only_nulls_is_dropped_with_a_warning() {
    run_devices(
        || json!([{ "id": "a", "params": { "maybe": null } }]),
        |store, outcome| {
            assert_eq!(entity_ids(outcome), ["urn:ngsi-ld:Device:a"], "{store}");
            let device = entity(&outcome.entities, "urn:ngsi-ld:Device:a");

            assert!(device.get("params").is_none(), "{store}: {device:?}");
            assert_eq!(device["raw"]["json"], json!({ "maybe": null }), "{store}");
            let only_null = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::ValueOnlyNull));
            assert_eq!(only_null.len(), 1, "{store}: {:?}", outcome.diagnostics);
            assert_eq!(
                only_null[0].headline, r#"Attribute `params` dropped: `{"maybe":null}` is not a value holding something other than null"#,
                "{store}"
            );
            assert!(outcome.coded(DiagnosticCode::Extractor(ExtractorCode::NullDropped)).is_empty(), "{store}");
            assert_eq!(outcome.warnings, 1 + V4_DEPRECATION, "{store}: {:?}", outcome.diagnostics);
        },
    );
}

#[test]
fn a_json_property_built_from_mappings_keeps_a_member_s_null() {
    run_devices(
        || json!([{ "id": "a", "info": { "x": null } }]),
        |store, outcome| {
            let device = entity(&outcome.entities, "urn:ngsi-ld:Device:a");

            assert_eq!(device["payload"]["type"], "JsonProperty", "{store}: {device:?}");
            assert_eq!(device["payload"]["json"], json!({ "info": { "x": null } }), "{store}");
            assert_eq!(outcome.warnings, V4_DEPRECATION, "{store}: {:?}", outcome.diagnostics);
        },
    );
}

/// An event whose payload is a `JsonProperty` read with no transformation from a field that, as
/// every CSV field does, carries its JSON as text.
const EVENT: &str = r#"{
    version: "v4",
    dataModel: "Event",
    identity: { entityName: "{{ id }}" },
    attributes: {
        payload: { type: "JsonProperty", source: "{{ raw }}" },
    },
}"#;

#[test]
fn a_json_property_with_no_transformation_reads_csv_text_as_the_object_it_encodes() {
    let events = r#"id,raw
E1,"{""source"":""aodb"",""rev"":3}"
"#;
    for store in STORES {
        let outcome = run_csv_end_to_end(store, events, &RunBinding::Mapping(EVENT), &["Event"], "");

        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:Event:E1"], "{store:?}");
        let event = entity(&outcome.entities, "urn:ngsi-ld:Event:E1");
        assert_eq!(
            event["payload"],
            json!({ "type": "JsonProperty", "json": { "source": "aodb", "rev": 3 } }),
            "{store:?}"
        );
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}

#[test]
fn a_json_property_with_no_transformation_drops_csv_text_that_is_no_payload_under_its_code() {
    let events = "id,raw\nE1,12.5\nE2,{oops\n";
    for store in STORES {
        let outcome = run_csv_end_to_end(store, events, &RunBinding::Mapping(EVENT), &["Event"], "");

        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:Event:E1", "urn:ngsi-ld:Event:E2"], "{store:?}");
        for id in ["urn:ngsi-ld:Event:E1", "urn:ngsi-ld:Event:E2"] {
            let event = entity(&outcome.entities, id);
            assert!(event.get("payload").is_none(), "{store:?}: {event:?}");
        }
        let misshapen = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::JsonPayloadMisshapen));
        assert_eq!(misshapen.len(), 1, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(misshapen[0].occurrences, 1, "{store:?}");
        let unreadable = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::JsonTextUnreadable));
        assert_eq!(unreadable.len(), 1, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(unreadable[0].occurrences, 1, "{store:?}");
        assert_eq!(outcome.warnings, 2 + V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}

/// A route whose stop codes are a list read item by item as integers.
const ROUTE: &str = r#"{
    version: "v4",
    dataModel: "Route",
    identity: { entityName: "{{ id }}" },
    attributes: {
        name: { source: "{{ name }}" },
        codes: { type: "ListProperty", source: "{{ codes }}", transformation: "integer" },
    },
}"#;

#[test]
fn a_list_property_under_integer_types_each_item() {
    for store in STORES {
        let outcome = run_end_to_end(
            store,
            &[RunInput {
                binding: RunBinding::Mapping(ROUTE),
                records: json!([{ "id": "a", "name": "north", "codes": ["1", "2"] }]),
            }],
            &["Route"],
            "",
        );

        let route = entity(&outcome.entities, "urn:ngsi-ld:Route:a");
        assert_eq!(route["codes"]["type"], "ListProperty", "{store:?}: {route:?}");
        assert_eq!(route["codes"]["valueList"], json!([1, 2]), "{store:?}");
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}

#[test]
fn a_list_property_with_an_unreadable_item_is_dropped_with_a_warning() {
    for store in STORES {
        let outcome = run_end_to_end(
            store,
            &[RunInput {
                binding: RunBinding::Mapping(ROUTE),
                records: json!([{ "id": "a", "name": "north", "codes": ["1", "x"] }]),
            }],
            &["Route"],
            "",
        );

        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:Route:a"], "{store:?}");
        let route = entity(&outcome.entities, "urn:ngsi-ld:Route:a");
        assert!(route.get("codes").is_none(), "{store:?}: {route:?}");
        assert_eq!(route["name"]["value"], "north", "{store:?}");
        let unreadable = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::NumberUnreadable));
        assert_eq!(unreadable.len(), 1, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(unreadable[0].headline, "Attribute `codes` dropped: `x` is not an integer", "{store:?}");
        assert_eq!(outcome.warnings, 1 + V4_DEPRECATION, "{store:?}");
    }
}

/// A site whose shape is any `GeoJSON` geometry, held by a Property so a `GeometryCollection` can be
/// written.
const SITE: &str = r#"{
    version: "v4",
    dataModel: "Site",
    identity: { entityName: "{{ id }}" },
    attributes: {
        shape: { source: "{{ shape }}", transformation: "geometry" },
    },
}"#;

#[test]
fn a_property_under_geometry_keeps_a_geometry_collection() {
    let collection = json!({ "type": "GeometryCollection", "geometries": [{ "type": "Point", "coordinates": [16.37, 48.2] }] });
    for store in STORES {
        let outcome = run_end_to_end(
            store,
            &[RunInput {
                binding: RunBinding::Mapping(SITE),
                records: json!([{ "id": "a", "shape": collection }]),
            }],
            &["Site"],
            "",
        );

        let site = entity(&outcome.entities, "urn:ngsi-ld:Site:a");
        assert_eq!(site["shape"]["type"], "Property", "{store:?}: {site:?}");
        assert_eq!(site["shape"]["value"], collection, "{store:?}");
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}

/// A building whose energy class is a vocabulary IRI and whose reference is a URN.
const BUILDING: &str = r#"{
    version: "v4",
    dataModel: "Building",
    identity: { entityName: "{{ id }}" },
    attributes: {
        level: { type: "VocabProperty", source: "{{ level }}" },
        reference: { source: "{{ reference }}", transformation: "urn" },
    },
}"#;

/// Runs the building mapping over `records` against every store, handing each outcome to `check`.
fn run_buildings(records: impl Fn() -> Value, check: impl Fn(&str, &RunOutcome)) {
    for store in STORES {
        let outcome = run_end_to_end(
            store,
            &[RunInput {
                binding: RunBinding::Mapping(BUILDING),
                records: records(),
            }],
            &["Building"],
            "",
        );

        check(&format!("{store:?}"), &outcome);
    }
}

#[test]
fn a_vocab_property_writes_its_iri_normalized() {
    run_buildings(
        || json!([{ "id": "a", "level": "HTTPS://Example.org/x" }]),
        |store, outcome| {
            let building = entity(&outcome.entities, "urn:ngsi-ld:Building:a");

            assert_eq!(building["level"]["type"], "VocabProperty", "{store}: {building:?}");
            assert_eq!(building["level"]["vocab"], "https://example.org/x", "{store}");
            assert_eq!(outcome.warnings, V4_DEPRECATION, "{store}: {:?}", outcome.diagnostics);
        },
    );
}

#[test]
fn a_property_under_urn_writes_the_normalized_urn() {
    run_buildings(
        || json!([{ "id": "a", "reference": "URN:NGSI-LD:Building:B-12" }]),
        |store, outcome| {
            let building = entity(&outcome.entities, "urn:ngsi-ld:Building:a");

            assert_eq!(building["reference"]["value"], "urn:ngsi-ld:Building:B-12", "{store}: {building:?}");
            assert_eq!(outcome.warnings, V4_DEPRECATION, "{store}: {:?}", outcome.diagnostics);
        },
    );
}

#[test]
fn an_identifier_that_does_not_parse_is_dropped_with_a_warning_under_its_code() {
    run_buildings(
        || json!([{ "id": "a", "level": "not an iri", "reference": "B-12" }]),
        |store, outcome| {
            assert_eq!(entity_ids(outcome), ["urn:ngsi-ld:Building:a"], "{store}");
            let building = entity(&outcome.entities, "urn:ngsi-ld:Building:a");

            assert!(building.get("level").is_none(), "{store}: {building:?}");
            assert!(building.get("reference").is_none(), "{store}: {building:?}");
            let iri = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::IriUnreadable));
            let urn = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::UrnUnreadable));
            assert_eq!(iri.len(), 1, "{store}: {:?}", outcome.diagnostics);
            assert_eq!(iri[0].headline, "Attribute `level` dropped: `not an iri` is not an IRI", "{store}");
            assert_eq!(urn.len(), 1, "{store}: {:?}", outcome.diagnostics);
            assert_eq!(urn[0].headline, "Attribute `reference` dropped: `B-12` is not a URN", "{store}");
        },
    );
}

/// A thing whose codes are split on a space, once into a `ListProperty` and once into a `Property`
/// read with the `array` transformation.
const SPLIT_CODES: &str = r#"{
    version: "v4",
    dataModel: "Thing",
    identity: { entityName: "{{ id }}" },
    attributes: {
        codes: { type: "ListProperty", source: "{{ codes | split(pat=' ') }}" },
        tags: { source: "{{ codes | split(pat=' ') }}", transformation: "array" },
    },
}"#;

#[test]
fn splitting_text_into_a_list_leaves_out_its_empty_pieces_and_blank_text_gives_no_attribute() {
    for store in STORES {
        let outcome = run_end_to_end(
            store,
            &[RunInput {
                binding: RunBinding::Mapping(SPLIT_CODES),
                records: json!([
                    { "id": "B", "codes": "" },
                    { "id": "C", "codes": " " },
                    { "id": "D", "codes": "BS  IN" },
                ]),
            }],
            &["Thing"],
            "",
        );

        assert_eq!(
            entity_ids(&outcome),
            ["urn:ngsi-ld:Thing:B", "urn:ngsi-ld:Thing:C", "urn:ngsi-ld:Thing:D"],
            "{store:?}"
        );
        for id in ["urn:ngsi-ld:Thing:B", "urn:ngsi-ld:Thing:C"] {
            let blank = entity(&outcome.entities, id);
            assert!(blank.get("codes").is_none(), "{store:?}: {blank:?}");
            assert!(blank.get("tags").is_none(), "{store:?}: {blank:?}");
        }
        let split = entity(&outcome.entities, "urn:ngsi-ld:Thing:D");
        assert_eq!(split["codes"]["valueList"], json!(["BS", "IN"]), "{store:?}");
        assert_eq!(split["tags"]["value"], json!(["BS", "IN"]), "{store:?}");
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}

/// A thing whose address joins a street and a house number with a literal separator, and whose
/// code puts a literal prefix in front of a field.
const LIST_SOURCES: &str = r#"{
    version: "v4",
    dataModel: "Thing",
    identity: { entityName: "{{ id }}" },
    attributes: {
        address: { source: ["{{ street }}", ", ", "{{ no }}"] },
        code: { source: ["Station-", "{{ code }}"] },
        kind: { source: ["fixed", " ", "site"] },
    },
}"#;

#[test]
fn a_list_source_whose_fields_are_all_absent_gives_no_attribute_while_a_partial_join_and_a_constant_are_written() {
    for store in STORES {
        let outcome = run_end_to_end(
            store,
            &[RunInput {
                binding: RunBinding::Mapping(LIST_SOURCES),
                records: json!([
                    { "id": "A", "street": "Main St", "no": 7, "code": "17" },
                    { "id": "B", "street": "", "no": 7, "code": null },
                    { "id": "C", "street": "", "no": null },
                ]),
            }],
            &["Thing"],
            "",
        );

        assert_eq!(
            entity_ids(&outcome),
            ["urn:ngsi-ld:Thing:A", "urn:ngsi-ld:Thing:B", "urn:ngsi-ld:Thing:C"],
            "{store:?}"
        );
        let full = entity(&outcome.entities, "urn:ngsi-ld:Thing:A");
        assert_eq!(full["address"]["value"], "Main St, 7", "{store:?}");
        assert_eq!(full["code"]["value"], "Station-17", "{store:?}");
        let partial = entity(&outcome.entities, "urn:ngsi-ld:Thing:B");
        assert_eq!(partial["address"]["value"], ", 7", "{store:?}");
        assert!(partial.get("code").is_none(), "{store:?}: {partial:?}");
        let empty = entity(&outcome.entities, "urn:ngsi-ld:Thing:C");
        assert!(empty.get("address").is_none(), "{store:?}: {empty:?}");
        assert!(empty.get("code").is_none(), "{store:?}: {empty:?}");
        for thing in [full, partial, empty] {
            assert_eq!(thing["kind"]["value"], "fixed site", "{store:?}");
        }
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}
