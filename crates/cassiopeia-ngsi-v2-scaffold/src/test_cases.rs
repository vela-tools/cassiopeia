//! The cases the rule tests scaffold, one per row of the rules, shared with the test that prints
//! every case and loads it.

use crate::{
    listed_cases::all_listed,
    test_case::{Case, attribute, device, entity, number_with, values_of, with_metadata},
};
use serde_json::{Value, json};

/// Every case of the rule tests, a broker's listing among them, which each prints as mapping format
/// v5 and loads.
pub fn all() -> Vec<Case> {
    let snapshot_cases = [
        ids_in_the_namespace(),
        ids_outside_the_namespace(),
        ids_of_both_kinds(),
        one_id_in_two_paths(),
        legal_names(),
        illegal_names(),
        names_of_one_repair(),
        entity_member_names(),
        entity_directive_names(),
        non_reified_property_names(),
        value_member_metadata(),
        member_metadata(),
        directive_metadata(),
        generated_or_output_only_metadata(),
        reserved_metadata(),
        location_of_text(),
        iri_entity_type(),
        illegal_entity_type(),
        types_without_case(),
        upper_case_location_type(),
        ngsi_ld_types(),
        other_types(),
        other_geometry_types(),
        date_and_time(),
        values_a_broker_would_expand(),
        mixed_array(),
        text_type_key(),
        types_of_several_kinds(),
        location(),
        bare_relationship(),
        namespaced_relationships(),
        relationships_of_both_kinds(),
        namespaced_relationship_without_target(),
        relationship_with_an_array(),
        relationship_to_bare_ids(),
        relationship_without_target(),
        object_type_in_every_entity(),
        object_type_against_the_name(),
        object_types_that_differ(),
        object_type_that_is_no_type_name(),
        both_observed_times(),
        timestamp_alone(),
        unit_codes(),
        unwritten_metadata(),
        other_metadata(),
        location_metadata(),
        expiring_entity(),
        paths_without_scope(),
        type_with_models(),
        decoded_device(),
        types_of_one_repair(),
        mixed_json_values(),
        unreadable_name(),
        repaired_metadata_name(),
        decoded_bracket_names(),
        bracketed_relationships(),
        list_relationship_with_a_known_target(),
        object_type_of_a_relationship_written_as_a_property(),
        object_types_that_differ_without_a_target(),
    ];
    snapshot_cases.into_iter().chain(all_listed()).collect()
}

/// `Device` ids in the NGSI-LD namespace.
pub fn ids_in_the_namespace() -> Case {
    Case::new(
        "Device",
        ["urn:ngsi-ld:Device:d-18", "urn:ngsi-ld:Device:d-19"].map(|id| entity("Device", id, json!({}))),
    )
}

/// `Device` ids outside the namespace, one a URN of another.
pub fn ids_outside_the_namespace() -> Case {
    Case::new("Device", ["d-17", "A^17", "urn:example:7"].map(|id| entity("Device", id, json!({}))))
}

/// `Device` ids of both kinds.
pub fn ids_of_both_kinds() -> Case {
    Case::new("Device", ["d-17", "urn:ngsi-ld:Device:d-18"].map(|id| entity("Device", id, json!({}))))
}

/// The `Device` `d-1` in `/A` and in `/B`.
pub fn one_id_in_two_paths() -> Case {
    Case::new(
        "Device",
        ["/A", "/B"].map(|path| entity("Device", "d-1", json!({"servicePath": attribute("Text", json!(path))}))),
    )
}

/// Names that are legal NGSI-LD names.
pub fn legal_names() -> Case {
    device(json!({"NO2": attribute("Number", json!(22)), "ns:temp": attribute("Number", json!(4)), "größe": attribute("Number", json!(3))}))
}

/// Names that are no NGSI-LD names.
pub fn illegal_names() -> Case {
    device(json!({
        "temperature-max": attribute("Number", json!(41.5)),
        "2ndFloor": attribute("Number", json!(2)),
        "a.b": attribute("Number", json!(1)),
        "a:b:c": attribute("Number", json!(1)),
        "_x": attribute("Number", json!(1)),
        "@context": attribute("Number", json!(1))
    }))
}

/// Two names that repair to one name.
pub fn names_of_one_repair() -> Case {
    device(json!({"a-b": attribute("Number", json!(1)), "a.b": attribute("Number", json!(2))}))
}

/// Attributes named as members of an entity.
pub fn entity_member_names() -> Case {
    device(json!({"scope": attribute("Text", json!("a")), "expiresAt": attribute("Text", json!("b"))}))
}

/// Attributes named as directives of an entity template.
pub fn entity_directive_names() -> Case {
    device(json!({"each": attribute("Text", json!("a")), "dataModel": attribute("Text", json!("b"))}))
}

/// Attributes named as the core context's non-reified Properties.
pub fn non_reified_property_names() -> Case {
    device(json!({
        "unitCode": attribute("Text", json!("GQ")),
        "observedAt": attribute("Text", json!("a")),
        "datasetId": attribute("Text", json!("b")),
        "createdAt": attribute("Text", json!("c")),
        "lang": attribute("Text", json!("en"))
    }))
}

/// The metadata `names` on a `Number`, each a `Text`.
fn text_metadata(names: &[&str]) -> Case {
    number_with(Value::Object(
        names.iter().map(|name| ((*name).to_owned(), json!({"type": "Text", "value": "x"}))).collect(),
    ))
}

/// Metadata named as value members.
pub fn value_member_metadata() -> Case {
    text_metadata(&["value", "object", "json"])
}

/// Metadata named as members of an attribute.
pub fn member_metadata() -> Case {
    text_metadata(&["observedAt", "datasetId", "expiresAt", "valueType", "objectType"])
}

/// Metadata named as directives of a declaration.
pub fn directive_metadata() -> Case {
    text_metadata(&["as", "geometry", "each"])
}

/// Metadata named as members a broker generates or only answers with.
pub fn generated_or_output_only_metadata() -> Case {
    text_metadata(&["createdAt", "instanceId", "previousValue", "entity", "ngsildproof"])
}

/// Metadata named as names an attribute keeps.
pub fn reserved_metadata() -> Case {
    text_metadata(&["type", "id", "scope", "lastUsedAt", "lang"])
}

/// A `location` that is no location.
pub fn location_of_text() -> Case {
    device(json!({"location": attribute("Text", json!("Gran Vía"))}))
}

/// An entity type that is an absolute IRI.
pub fn iri_entity_type() -> Case {
    Case::new(
        "urn:phenomenon:temperature",
        [entity("urn:phenomenon:temperature", "t-1", json!({"reading": attribute("Number", json!(4))}))],
    )
}

/// An entity type that is no type name.
pub fn illegal_entity_type() -> Case {
    Case::new("Room-1", [entity("Room-1", "r-1", json!({"floor": attribute("Number", json!(1))}))])
}

/// Attribute types written in another case.
pub fn types_without_case() -> Case {
    device(json!({
        "refDevice": attribute("relationship", json!("d-17")),
        "seenAt": attribute("datetime", json!("2026-12-02T09:50:00.000Z")),
        "fixedAt": attribute("Iso8601", json!("2026-12-02T09:50:00.000Z"))
    }))
}

/// A location type written in another case.
pub fn upper_case_location_type() -> Case {
    device(json!({"area": attribute("GEO:JSON", json!({"type": "Point", "coordinates": [-3.7, 40.4]}))}))
}

/// The NGSI-LD attribute types as NGSI-v2 types.
pub fn ngsi_ld_types() -> Case {
    device(json!({
        "label": attribute("LanguageProperty", json!({"en": "Sensor"})),
        "category": attribute("VocabProperty", json!("sensor")),
        "readings": attribute("ListProperty", json!([1, 2])),
        "parts": attribute("ListRelationship", json!(["urn:ngsi-ld:Part:p-1"])),
        "settings": attribute("JsonProperty", json!({"on": true}))
    }))
}

/// Types any of which gives a Property.
pub fn other_types() -> Case {
    device(json!({
        "count": attribute("Number", json!(1)),
        "name": attribute("Text", json!("a")),
        "on": attribute("Boolean", json!(true)),
        "address": attribute("StructuredValue", json!({"streetAddress": "Gran Vía 1"})),
        "comment": attribute("TextUnrestricted", json!("a")),
        "temperature": attribute("urn:phenomenon:temperature", json!(4))
    }))
}

/// Geometry types other than the five location types.
pub fn other_geometry_types() -> Case {
    device(Value::Object(
        [
            "GeoProperty",
            "Point",
            "LineString",
            "Polygon",
            "MultiPoint",
            "MultiLineString",
            "MultiPolygon",
            "geo:multipoint",
        ]
        .iter()
        .enumerate()
        .map(|(index, kind)| (format!("shape{index}"), attribute(kind, json!({"type": "Point", "coordinates": [1, 2]}))))
        .collect(),
    ))
}

/// The types `Date` and `Time`.
pub fn date_and_time() -> Case {
    device(json!({"day": attribute("Date", json!("2026-12-02")), "hour": attribute("Time", json!("09:50:00"))}))
}

/// Values holding keys a broker would expand.
pub fn values_a_broker_would_expand() -> Case {
    device(json!({
        "config": attribute("StructuredValue", json!({"type": 3, "on": true})),
        "extra": attribute("StructuredValue", json!({"a": [{"@id": "x"}]})),
        "parts": attribute("StructuredValue", json!([{"id": 5}]))
    }))
}

/// An array holding such a key and holding anything but objects.
pub fn mixed_array() -> Case {
    device(json!({"mixed": attribute("StructuredValue", json!([1, {"type": 3}]))}))
}

/// A value whose `type` is text.
pub fn text_type_key() -> Case {
    device(json!({"address": attribute("StructuredValue", json!({"type": "PostalAddress", "streetAddress": "Gran Vía 1"}))}))
}

/// One attribute served as a `Relationship` and as a `Text`.
pub fn types_of_several_kinds() -> Case {
    Case::new(
        "Device",
        [
            entity("Device", "d-17", json!({"owner": attribute("Relationship", json!("urn:ngsi-ld:Person:p-1"))})),
            entity("Device", "d-18", json!({"owner": attribute("Text", json!("Ana"))})),
        ],
    )
}

/// An attribute of a location type.
pub fn location() -> Case {
    device(json!({"location": attribute("geo:point", json!("40.4238, -3.7122"))}))
}

/// `refDevice` with a bare id, and a type `Device`.
pub fn bare_relationship() -> Case {
    values_of("refDevice", "Relationship", &[json!("d-17")])
}

/// `refDevice` with ids in the namespace, and a type `Device`.
pub fn namespaced_relationships() -> Case {
    values_of(
        "refDevice",
        "Relationship",
        &[json!("urn:ngsi-ld:Device:d-18"), json!("urn:ngsi-ld:Device:d-19")],
    )
}

/// `refDevice` with ids of both kinds, and a type `Device`.
pub fn relationships_of_both_kinds() -> Case {
    values_of("refDevice", "Relationship", &[json!("d-17"), json!("urn:ngsi-ld:Device:d-18")])
}

/// `refPart` with ids in the namespace, and no type `Part`.
pub fn namespaced_relationship_without_target() -> Case {
    values_of("refPart", "Relationship", &[json!("urn:ngsi-ld:Part:p-1"), json!("urn:ngsi-ld:Part:p-2")])
}

/// `refSensor` with ids in the namespace, one an array of them.
pub fn relationship_with_an_array() -> Case {
    values_of(
        "refSensor",
        "Relationship",
        &[json!("urn:ngsi-ld:Sensor:s-1"), json!(["urn:ngsi-ld:Sensor:s-2", "urn:ngsi-ld:Sensor:s-3"])],
    )
}

/// `refDevice` with an array of bare ids, and a type `Device`.
pub fn relationship_to_bare_ids() -> Case {
    values_of("refDevice", "Relationship", &[json!(["d-17", "d-18"])])
}

/// `refStation` with a bare id, and no type `Station`.
pub fn relationship_without_target() -> Case {
    values_of("refStation", "Relationship", &[json!("s-1")])
}

/// The `Relationship` `hasSensor` whose `objectType` is `Device` in every entity.
pub fn object_type_in_every_entity() -> Case {
    device(json!({"hasSensor": with_metadata("Relationship", json!("d-17"), json!({"objectType": {"type": "Text", "value": "Device"}}))}))
}

/// `refDevice` whose `objectType` is `Sensor`, and a type `Device`.
pub fn object_type_against_the_name() -> Case {
    device(json!({"refDevice": with_metadata("Relationship", json!("d-17"), json!({"objectType": {"type": "Text", "value": "Sensor"}}))}))
}

/// `refDevice` whose `objectType` is `Sensor` in one entity and `Gauge` in another, and a type
/// `Device`.
pub fn object_types_that_differ() -> Case {
    Case::new(
        "Device",
        [("d-17", "Sensor"), ("d-18", "Gauge")].map(|(id, object_type)| {
            entity(
                "Device",
                id,
                json!({"refDevice": with_metadata("Relationship", json!("d-17"), json!({"objectType": {"type": "Text", "value": object_type}}))}),
            )
        }),
    )
}

/// `refDevice` whose `objectType` is `Room-1`, and a type `Device`.
pub fn object_type_that_is_no_type_name() -> Case {
    device(json!({"refDevice": with_metadata("Relationship", json!("d-17"), json!({"objectType": {"type": "Text", "value": "Room-1"}}))}))
}

/// An attribute carrying `TimeInstant` and `timestamp`.
pub fn both_observed_times() -> Case {
    number_with(json!({
        "TimeInstant": {"type": "DateTime", "value": "2026-12-02T09:50:00.000Z"},
        "timestamp": {"type": "DateTime", "value": "2026-12-02T09:55:00.000Z"}
    }))
}

/// An attribute carrying `timestamp` alone.
pub fn timestamp_alone() -> Case {
    number_with(json!({"timestamp": {"type": "DateTime", "value": "2026-12-02T09:55:00.000Z"}}))
}

/// `unitCode` on a `Number`, a `geo:json` and a `LanguageProperty`.
pub fn unit_codes() -> Case {
    let unit = json!({"unitCode": {"type": "Text", "value": "GQ"}});
    device(json!({
        "n": with_metadata("Number", json!(22), unit.clone()),
        "location": with_metadata("geo:json", json!({"type": "Point", "coordinates": [-3.7, 40.4]}), unit.clone()),
        "label": with_metadata("LanguageProperty", json!({"en": "a"}), unit)
    }))
}

/// The metadata of the broker and those that instruct it.
pub fn unwritten_metadata() -> Case {
    number_with(json!({
        "dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z"},
        "dateModified": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z"},
        "ignoreType": {"type": "Boolean", "value": true},
        "evalPriority": {"type": "Number", "value": 1},
        "TextUnrestricted": {"type": "Boolean", "value": true}
    }))
}

/// Metadata of a `Number`, a `Relationship` with an id in the namespace and a `DateTime`.
pub fn other_metadata() -> Case {
    number_with(json!({
        "accuracy": {"type": "Number", "value": 0.5},
        "measuredBy": {"type": "Relationship", "value": "urn:ngsi-ld:Sensor:s-1"},
        "calibratedAt": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z"}
    }))
}

/// A metadata of a location type.
pub fn location_metadata() -> Case {
    number_with(json!({"position": {"type": "geo:point", "value": "40.4238, -3.7122"}}))
}

/// An entity with `dateExpires`.
pub fn expiring_entity() -> Case {
    Case::new(
        "Alert",
        [entity(
            "Alert",
            "alert-7",
            json!({"dateExpires": attribute("DateTime", json!("2026-12-03T09:00:00.000Z"))}),
        )],
    )
}

/// Entities in service paths that give no scope, and in one that does.
pub fn paths_without_scope() -> Case {
    Case::new(
        "Station",
        [("s-1", "/"), ("s-2", "/2026/Stations"), ("s-3", "/Madrid/Stations")]
            .map(|(id, path)| entity("Station", id, json!({"servicePath": attribute("Text", json!(path))}))),
    )
}

/// A type whose name a model of the catalog has.
pub fn type_with_models() -> Case {
    Case::new("AirQualityObserved", [entity("AirQualityObserved", "a-1", json!({}))]).with_models(&["dataModel.Environment/AirQualityObserved"])
}

/// A `Device` with values of text and of other kinds, decoded.
pub fn decoded_device() -> Case {
    device(json!({
        "name": attribute("Text", json!("Sensor%20%3CA%3E")),
        "batteryLevel": attribute("Number", json!(0.8)),
        "n": with_metadata("Number", json!(22), json!({"unitCode": {"type": "Text", "value": "GQ"}, "source": {"type": "Text", "value": "a%3Bb"}}))
    }))
    .decoded()
}

/// The entity types `Room-1` and `Room_1`, the first of which repairs to the second.
pub fn types_of_one_repair() -> Case {
    Case::new(
        "Room-1",
        [
            entity("Room-1", "r-1", json!({"floor": attribute("Number", json!(1))})),
            entity("Room_1", "r-2", json!({"floor": attribute("Number", json!(2))})),
        ],
    )
}

/// Values holding keys a broker would expand beside values of other kinds, in two entities.
pub fn mixed_json_values() -> Case {
    Case::new(
        "Device",
        [
            entity(
                "Device",
                "d-17",
                json!({"config": attribute("StructuredValue", json!({"type": 3})), "parts": attribute("StructuredValue", json!([{"id": 5}]))}),
            ),
            entity(
                "Device",
                "d-18",
                json!({"config": attribute("StructuredValue", json!(5)), "parts": attribute("StructuredValue", json!([{"a": 1}, "x"]))}),
            ),
        ],
    )
}

/// A name no template can read, beside one any can.
pub fn unreadable_name() -> Case {
    device(json!({"a'b\"c": attribute("Number", json!(1)), "n": attribute("Number", json!(2))}))
}

/// A metadata whose name is no NGSI-LD name.
pub fn repaired_metadata_name() -> Case {
    number_with(json!({"accuracy-pct": {"type": "Number", "value": 0.5}}))
}

/// Text values, decoded, of names read through brackets, one with a `unitCode`.
pub fn decoded_bracket_names() -> Case {
    device(json!({
        "display-name": attribute("Text", json!("A%20B")),
        "t-max": with_metadata("Number", json!(41.5), json!({"unitCode": {"type": "Text", "value": "CEL"}}))
    }))
    .decoded()
}

/// Relationships, a list relationship and a vocabulary property whose names are read through
/// brackets, in two entities: `ns:hasPart` with an id in the namespace and an array of them,
/// `ns:madeBy` with ids in the namespace and no type `Maker`, `has-device` with the `objectType`
/// `Device`, `has-parts` of the type `ListRelationship` and `ns:category` of the type
/// `VocabProperty`.
pub fn bracketed_relationships() -> Case {
    Case::new(
        "Device",
        [
            ("d-17", json!("urn:ngsi-ld:Part:p-1"), "urn:ngsi-ld:Maker:m-1"),
            ("d-18", json!(["urn:ngsi-ld:Part:p-2", "urn:ngsi-ld:Part:p-3"]), "urn:ngsi-ld:Maker:m-2"),
        ]
        .map(|(id, part, maker)| {
            entity(
                "Device",
                id,
                json!({
                    "ns:hasPart": attribute("Relationship", part),
                    "ns:madeBy": attribute("Relationship", json!(maker)),
                    "has-device": with_metadata("Relationship", json!("d-17"), json!({"objectType": {"type": "Text", "value": "Device"}})),
                    "has-parts": attribute("ListRelationship", json!(["urn:ngsi-ld:Part:p-1"])),
                    "ns:category": attribute("VocabProperty", json!("sensor"))
                }),
            )
        }),
    )
}

/// `refDevice` with an id in the namespace and an array of them, and a type `Device`.
pub fn list_relationship_with_a_known_target() -> Case {
    values_of(
        "refDevice",
        "Relationship",
        &[json!("urn:ngsi-ld:Device:d-18"), json!(["urn:ngsi-ld:Device:d-19"])],
    )
}

/// Relationships written as Properties that carry `objectType`: `refDevice` holding an array of bare
/// ids, with `objectType` `Sensor` and a type `Device`, and `refStation` holding a bare id, with
/// `objectType` `Station` in one entity and `Halt` in the other, and no type of either name.
pub fn object_type_of_a_relationship_written_as_a_property() -> Case {
    Case::new(
        "Device",
        [("d-17", "Station"), ("d-18", "Halt")].map(|(id, station)| {
            entity(
                "Device",
                id,
                json!({
                    "refDevice": with_metadata("Relationship", json!(["d-17", "d-18"]), json!({"objectType": {"type": "Text", "value": "Sensor"}})),
                    "refStation": with_metadata("Relationship", json!("s-1"), json!({"objectType": {"type": "Text", "value": station}}))
                }),
            )
        }),
    )
}

/// `refPart` with ids in the namespace whose `objectType` is `Part` in one entity and `Piece` in
/// another, and no type of either name.
pub fn object_types_that_differ_without_a_target() -> Case {
    Case::new(
        "Device",
        [("d-17", "Part"), ("d-18", "Piece")].map(|(id, object_type)| {
            entity(
                "Device",
                id,
                json!({"refPart": with_metadata("Relationship", json!("urn:ngsi-ld:Part:p-1"), json!({"objectType": {"type": "Text", "value": object_type}}))}),
            )
        }),
    )
}
