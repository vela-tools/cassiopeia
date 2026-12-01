//! A template whose whole output is one expression gives a format v5 `Property` with no `as` the
//! expression's value with its JSON type, whatever form the expression takes: a list comprehension,
//! with or without a condition, a map literal, with or without a spread, a conditional expression,
//! or the `pairs` filter.
//!
//! Each template is resolved along the path a `Property`'s value takes: read from the record, then
//! converted as the declaration says.

use crate::attribute::{
    resolution_fixture::{Resolution, name},
    value_resolution::{convert_declared, read_declared},
};
use cassiopeia_ir::attribute_content::AttributeContent;
use pretty_assertions::assert_eq;
use serde_json::{Value as JsonValue, json};

/// The value, as JSON, of the format v5 `Property` declared as `{ value: "<template>" }` over
/// `record`, or `None` when it holds none, checked to have dropped no null and refused no value.
fn held(template: &str, record: JsonValue) -> Option<JsonValue> {
    let resolution = Resolution::v5(&format!(r#"{{ value: "{template}" }}"#), record);
    let read = read_declared(&resolution.context(), &name("value"), resolution.declared()).unwrap();
    let content = convert_declared::<AttributeContent>(&resolution.context(), &name("value"), read);

    assert!(resolution.dropped.nulls.is_empty(), "{template}");
    assert!(resolution.dropped.unusable_values.is_empty(), "{template}");
    content.map(|content| match content {
        AttributeContent::Value(value) => serde_json::to_value(value).unwrap(),
        other @ (AttributeContent::Json(_) | AttributeContent::Vocab(_) | AttributeContent::Language(_)) => {
            panic!("expected the value of a Property, got {other:?}")
        }
    })
}

#[test]
fn a_list_comprehension_of_map_literals_gives_an_array_of_objects() {
    assert_eq!(
        held("{{ [ {'a': r.x} for r in rows ] }}", json!({ "rows": [{ "x": 1 }, { "x": 2 }] })),
        Some(json!([{ "a": 1 }, { "a": 2 }]))
    );
}

#[test]
fn a_list_comprehension_with_a_condition_gives_the_array_of_the_items_it_keeps() {
    assert_eq!(
        held("{{ [ r.x for r in rows if r.x > 1 ] }}", json!({ "rows": [{ "x": 1 }, { "x": 2 }] })),
        Some(json!([2]))
    );
}

#[test]
fn a_list_comprehension_behind_a_guard_gives_its_array_or_nothing_when_the_guard_fails() {
    const GUARDED: &str = "{% if rows %}{{ [ r.x for r in rows ] }}{% endif %}";

    assert_eq!(held(GUARDED, json!({ "rows": [{ "x": 1 }, { "x": 2 }] })), Some(json!([1, 2])));
    assert_eq!(held(GUARDED, json!({ "other": 1 })), None);
}

#[test]
fn a_map_literal_spreading_a_conditional_map_has_the_member_only_where_the_item_has_its_field() {
    assert_eq!(
        held(
            "{{ [ {'a': r.x, ...({'b': r.y} if r.y is defined else {}) } for r in rows ] }}",
            json!({ "rows": [{ "x": 1 }, { "x": 2, "y": 3 }] })
        ),
        Some(json!([{ "a": 1 }, { "a": 2, "b": 3 }]))
    );
}

#[test]
fn a_nested_map_literal_closed_by_spaced_braces_gives_the_object() {
    assert_eq!(
        held("{{ {'outer': {'inner': x} } }}", json!({ "x": 1 })),
        Some(json!({ "outer": { "inner": 1 } }))
    );
}

#[test]
fn a_conditional_expression_gives_the_text_of_the_branch_it_takes_blank_text_included() {
    const CONDITIONAL: &str = "{{ (t | lower) if t is defined else '' }}";

    assert_eq!(held(CONDITIONAL, json!({ "t": "KEY" })), Some(json!("key")));
    assert_eq!(held(CONDITIONAL, json!({ "other": 1 })), Some(json!("")));
}

#[test]
fn pairs_gives_the_entries_of_a_map_as_key_value_arrays_in_the_order_of_the_map() {
    assert_eq!(
        held("{{ m | pairs }}", json!({ "m": { "bike": 8, "ebike": 8 } })),
        Some(json!([["bike", 8], ["ebike", 8]]))
    );
    assert_eq!(
        held("{{ m | pairs }}", json!({ "m": { "ebike": 3, "bike": 8 } })),
        Some(json!([["ebike", 3], ["bike", 8]]))
    );
}
