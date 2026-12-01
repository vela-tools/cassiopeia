//! A name a template binds itself, as the variable of a list comprehension or the loop variable of a
//! `{% for %}` statement, is the template's own: a record field of that name is never read in its
//! place, and the name `item` reads no item, in a format v5 `Property` outside any `each`.

use crate::attribute::resolution_fixture::v5_property_value;
use pretty_assertions::assert_eq;
use serde_json::json;

#[test]
fn a_list_comprehension_reads_its_own_variable_not_a_record_field_of_that_name() {
    const LISTED: &str = "{{ [ h.x for h in rows ] }}";

    assert_eq!(v5_property_value(LISTED, json!({ "rows": [{ "x": 1 }, { "x": 2 }] })), Some(json!([1, 2])));
    assert_eq!(
        v5_property_value(LISTED, json!({ "rows": [{ "x": 1 }, { "x": 2 }], "h": { "x": 9 } })),
        Some(json!([1, 2]))
    );
}

#[test]
fn a_list_comprehension_binding_item_outside_each_reads_its_own_variable() {
    const LISTED: &str = "{{ [ item.x for item in rows ] }}";

    assert_eq!(v5_property_value(LISTED, json!({ "rows": [{ "x": 1 }, { "x": 2 }] })), Some(json!([1, 2])));
    assert_eq!(
        v5_property_value(LISTED, json!({ "rows": [{ "x": 1 }, { "x": 2 }], "item": { "x": 9 } })),
        Some(json!([1, 2]))
    );
}

#[test]
fn a_loop_binding_item_outside_each_reads_its_own_variable_and_renders_text() {
    const LOOPED: &str = "{% for item in this.rows %}{{ item.x }}{% endfor %}";

    assert_eq!(v5_property_value(LOOPED, json!({ "rows": [{ "x": 1 }, { "x": 2 }] })), Some(json!("12")));
    assert_eq!(
        v5_property_value(LOOPED, json!({ "rows": [{ "x": 1 }, { "x": 2 }], "item": { "x": 9 } })),
        Some(json!("12"))
    );
}
