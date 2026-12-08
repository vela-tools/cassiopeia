//! The cases the rule tests scaffold from a broker's sample and its listing of its entity types,
//! shared with the test that prints every case and loads it.

use crate::test_case::{Case, attribute, device, entity};
use serde_json::{Value, json};

/// Every case of a sample and a listing, which each prints as mapping format v5 and loads.
pub fn all_listed() -> [Case; 7] {
    [
        unsampled_attribute(),
        unsampled_relationship(),
        partly_sampled_type(),
        type_with_a_comma(),
        type_served_no_entity(),
        kinds_widened_by_the_listing(),
        attributes_in_the_sample_order_then_the_listing_order(),
    ]
}

/// One `Device` listed with its attributes `attributes`, as a broker lists `count` entities of it.
fn device_listing(count: u64, attributes: &Value) -> Value {
    json!([{"type": "Device", "attrs": attributes, "count": count}])
}

/// The `Device` `d-17` with a `name`, listed with `humidity`, a `Number` no sampled entity carries.
pub fn unsampled_attribute() -> Case {
    device(json!({"name": attribute("Text", json!("Sensor A"))}))
        .with_listing(device_listing(1, &json!({"humidity": {"types": ["Number"]}, "name": {"types": ["Text"]}})))
}

/// The `Device` `d-17` with a `name`, listed with `refGateway`, a `Relationship` no sampled entity
/// carries, though the listing names the type `Gateway` its name points at.
pub fn unsampled_relationship() -> Case {
    device(json!({"name": attribute("Text", json!("Sensor A"))})).with_listing(json!([
        {"type": "Device", "attrs": {"name": {"types": ["Text"]}, "refGateway": {"types": ["Relationship"]}}, "count": 1},
        {"type": "Gateway", "attrs": {}, "count": 1}
    ]))
}

/// Two `Device` entities of the 12 the broker lists.
pub fn partly_sampled_type() -> Case {
    Case::new(
        "Device",
        ["d-17", "d-18"].map(|id| entity("Device", id, json!({"name": attribute("Text", json!("Sensor"))}))),
    )
    .with_listing(device_listing(12, &json!({"name": {"types": ["Text"]}})))
}

/// The type `A,B`, which no request can ask for alone, listed with a `Number` and a `Relationship`.
pub fn type_with_a_comma() -> Case {
    Case::new("A,B", Vec::new()).with_listing(json!([
        {"type": "A,B", "attrs": {"n": {"types": ["Number"]}, "refDevice": {"types": ["Relationship"]}}, "count": 3},
        {"type": "Device", "attrs": {}, "count": 1}
    ]))
}

/// The type `Device`, listed with a `Number`, whose sample the broker answered with no entity.
pub fn type_served_no_entity() -> Case {
    Case::new("Device", Vec::new()).with_listing(device_listing(2, &json!({"n": {"types": ["Number"]}})))
}

/// The `Device` `d-17` whose `owner` was sampled as `Text`, which the listing finds as a
/// `Relationship` too.
pub fn kinds_widened_by_the_listing() -> Case {
    device(json!({"owner": attribute("Text", json!("Ana"))})).with_listing(device_listing(1, &json!({"owner": {"types": ["Relationship", "Text"]}})))
}

/// The `Device` `d-17` with `name` then `batteryLevel`, listed by name with `alpha` and `humidity`
/// beside them.
pub fn attributes_in_the_sample_order_then_the_listing_order() -> Case {
    device(json!({"name": attribute("Text", json!("Sensor A")), "batteryLevel": attribute("Number", json!(0.8))})).with_listing(device_listing(
        1,
        &json!({"alpha": {"types": ["Number"]}, "batteryLevel": {"types": ["Number"]}, "humidity": {"types": ["Number"]}, "name": {"types": ["Text"]}}),
    ))
}
