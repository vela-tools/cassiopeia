//! The Tera 2 forms that replace what Tera 1 templates relied on, resolved as the value of a format
//! v5 `Property` with no `as`: a list comprehension in place of `map` and `filter`, spread in place
//! of `concat`, `+` that adds numbers only, and a `unique` that ignores the arguments Tera 1's took.

use crate::attribute::resolution_fixture::{v5_property_failure, v5_property_value};
use pretty_assertions::assert_eq;
use serde_json::{Value as JsonValue, json};

/// A record of two stations and two items on different lines.
fn stations_and_items() -> JsonValue {
    json!({
        "stations": [{ "code": "A" }, { "code": "B" }],
        "items": [{ "id": 1, "line": "U1" }, { "id": 2, "line": "U2" }],
    })
}

/// A record of two lists of numbers.
fn two_lists() -> JsonValue {
    json!({ "a": [1, 2], "b": [3] })
}

#[test]
fn a_list_comprehension_maps_and_filters_a_list() {
    assert_eq!(
        v5_property_value("{{ [s.code for s in stations] }}", stations_and_items()),
        Some(json!(["A", "B"]))
    );
    assert_eq!(
        v5_property_value("{{ [x for x in items if x.line == 'U1'] }}", stations_and_items()),
        Some(json!([{ "id": 1, "line": "U1" }]))
    );
}

#[test]
fn spread_joins_two_lists_where_plus_fails_the_template() {
    assert_eq!(v5_property_value("{{ [...a, ...b] }}", two_lists()), Some(json!([1, 2, 3])));
    v5_property_failure("{{ a + b }}", two_lists());
}

#[test]
fn unique_ignores_the_arguments_tera_one_took_and_tells_case_apart() {
    for template in ["{{ codes | unique }}", "{{ codes | unique(case_sensitive=false) }}"] {
        assert_eq!(
            v5_property_value(template, json!({ "codes": ["a", "A", "a"] })),
            Some(json!(["a", "A"])),
            "{template}"
        );
    }
}
