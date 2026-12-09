//! Where one JSON value first departs from another, for a mismatch that names it.

use serde_json::Value;

/// Where `found` first departs from `expected`, as a JSON pointer below `at` and the two values, or
/// `None` when they are equal.
pub(crate) fn first_difference(expected: &Value, found: &Value, at: &str) -> Option<String> {
    match (expected, found) {
        (Value::Object(expected), Value::Object(found)) => {
            let names = expected.keys().chain(found.keys().filter(|name| !expected.contains_key(*name)));
            names.into_iter().find_map(|name| {
                let at = format!("{at}/{name}");
                match (expected.get(name), found.get(name)) {
                    (Some(expected), Some(found)) => first_difference(expected, found, &at),
                    (Some(_), None) => Some(format!("`{at}` is missing")),
                    (None, Some(_)) => Some(format!("`{at}` is more")),
                    (None, None) => None,
                }
            })
        }
        (Value::Array(expected_items), Value::Array(found_items)) if expected_items.len() == found_items.len() => expected_items
            .iter()
            .zip(found_items)
            .enumerate()
            .find_map(|(index, (expected, found))| first_difference(expected, found, &format!("{at}/{index}"))),
        (expected, found) if expected == found => None,
        (expected, found) => Some(format!("`{at}` is {found}, not {expected}")),
    }
}

#[cfg(test)]
mod tests {
    use crate::value_difference::first_difference;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn the_first_difference_is_named_by_its_pointer() {
        let expected = json!({ "Device.json": [{ "id": "a", "name": "x" }] });

        assert_eq!(first_difference(&expected, &expected, ""), None);
        assert_eq!(
            first_difference(&expected, &json!({ "Device.json": [{ "id": "a", "name": "y" }] }), ""),
            Some("`/Device.json/0/name` is \"y\", not \"x\"".to_owned())
        );
        assert_eq!(
            first_difference(&expected, &json!({ "Device.json": [] }), ""),
            Some("`/Device.json` is [], not [{\"id\":\"a\",\"name\":\"x\"}]".to_owned())
        );
    }
}
