//! Templates whose whole output is one expression, run end to end in a mapping format v5 document:
//! a list comprehension, a map literal spreading a conditional map, and a nested map literal each
//! write a `Property` holding the structured value they build, not its text.

use crate::end_to_end::{
    mapping_v5::{entity, run},
    mapping_v5_values::assert_silent,
};
use pretty_assertions::assert_eq;
use serde_json::json;

/// A depot whose attributes each build a structured value from its record in one expression.
const DEPOT: &str = r#"{
    version: "v5",
    entities: {
        depot: {
            id: "urn:ngsi-ld:Depot:{{ id }}",
            type: "Depot",
            listed: { value: "{{ [ {'a': r.x} for r in rows ] }}" },
            spread: { value: "{{ [ {'a': r.x, ...({'b': r.y} if r.y is defined else {}) } for r in rows ] }}" },
            nested: { value: "{{ {'outer': {'inner': x} } }}" },
        },
    },
}"#;

#[test]
fn a_comprehension_a_spread_and_a_nested_map_literal_write_the_structured_values_they_build() {
    let records = json!([{ "id": "1", "rows": [{ "x": 1 }, { "x": 2, "y": 3 }], "x": 1 }]);

    for outcome in run(DEPOT, &records, &["Depot"], "") {
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Depot:1"),
            &json!({
                "id": "urn:ngsi-ld:Depot:1",
                "type": "Depot",
                "listed": { "type": "Property", "value": [{ "a": 1 }, { "a": 2 }] },
                "spread": { "type": "Property", "value": [{ "a": 1 }, { "a": 2, "b": 3 }] },
                "nested": { "type": "Property", "value": { "outer": { "inner": 1 } } },
            })
        );
        assert_silent(&outcome);
    }
}
