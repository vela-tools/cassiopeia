use cassiopeia_ngsi_ld::value::reported_text::is_blank;
use serde_json::Value as JsonValue;

/// Flattens the parts into one list, splicing in every array and keeping every null item, as the
/// `array` transformation gathers them.
///
/// A part that is null or blank text contributes nothing: keeping a blank would emit `[""]` for an
/// empty cell. A text part that reads as a JSON array is spliced in like an array part, since a CSV
/// source can carry an array only as its text; any other text, such as `BS IN`, is one item. A
/// blank text item of a spliced array contributes nothing either, as a blank part does, so splitting
/// `BS  IN` on a space gives `["BS", "IN"]` and splitting blank text gives no value. Every other
/// item is spliced in as it is, nulls included, for the declaration's type to admit. An empty list
/// carries no value.
#[must_use]
pub fn aggregate(parts: impl IntoIterator<Item = JsonValue>) -> Option<Vec<JsonValue>> {
    let mut items = Vec::new();
    for part in parts {
        match part {
            JsonValue::Array(array) => splice(&mut items, array),
            JsonValue::Null => {}
            JsonValue::String(text) if is_blank(&text) => {}
            JsonValue::String(text) => match serde_json::from_str::<JsonValue>(&text).ok() {
                Some(JsonValue::Array(array)) => splice(&mut items, array),
                Some(JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Object(_)) | None => {
                    items.push(JsonValue::String(text));
                }
            },
            JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Object(_) => items.push(part),
        }
    }

    if items.is_empty() { None } else { Some(items) }
}

/// Appends the items of `array` to `items`, leaving out each blank text item.
fn splice(items: &mut Vec<JsonValue>, array: Vec<JsonValue>) {
    items.extend(array.into_iter().filter(|item| !matches!(item, JsonValue::String(text) if is_blank(text))));
}

#[cfg(test)]
mod tests {
    use crate::reading::aggregate::aggregate;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    #[test]
    fn aggregating_keeps_null_items_and_splices_array_text() {
        assert_eq!(aggregate([json!("[1,null]"), json!(2)]), Some(vec![json!(1), JsonValue::Null, json!(2)]));
    }

    #[test]
    fn aggregating_leaves_out_the_blank_text_items_of_an_array_part_and_of_array_text() {
        assert_eq!(
            aggregate([json!(["BS", "", "IN"]), json!(r#"["  ",null,7]"#)]),
            Some(vec![json!("BS"), json!("IN"), JsonValue::Null, json!(7)])
        );
    }

    #[test]
    fn aggregating_array_parts_of_only_blank_text_items_reads_nothing() {
        assert_eq!(aggregate([json!([""]), json!(["", ""]), json!(r#"[" "]"#)]), None);
    }

    #[test]
    fn aggregating_absent_parts_reads_nothing() {
        assert_eq!(aggregate([JsonValue::Null, json!("")]), None);
    }

    #[test]
    fn text_that_is_no_json_array_is_one_item() {
        assert_eq!(
            aggregate([json!("BS IN"), json!(r#"{"a":1}"#)]),
            Some(vec![json!("BS IN"), json!(r#"{"a":1}"#)])
        );
    }
}
