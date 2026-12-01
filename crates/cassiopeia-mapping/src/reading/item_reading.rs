use crate::{
    conversion::value_reading::ValueReading,
    reading::{
        read_context::ReadContext,
        value_admission,
        value_read::{Absence, ReadValue, ValueRead},
        value_reader::read_value,
        value_refusal::ValueRefusal,
    },
};
use cassiopeia_ngsi_ld::value::{omitted_nulls::OmittedNulls, types::Value};
use serde_json::Value as JsonValue;

/// Reads each item of a gathered list the way `reading` names, as a `ListProperty` declaring that
/// transformation reads its `valueList` (ETSI GS CIM 009 v1.9.1 clause 4.5.21.2), and returns the
/// list of what the items read as.
///
/// Each null item is left out and counted, since no item can be null (clause 4.5.0). An item the
/// reading refuses, or reads as nothing, refuses the whole list, since a list's order carries
/// meaning and no item may vanish from it unannounced.
///
/// # Errors
/// Returns the refusal of an item, or of a list holding only null items, as not
/// [`RequiredValue::NonNull`](crate::reading::required_value::RequiredValue::NonNull).
pub fn read_each(items: Vec<JsonValue>, reading: ValueReading, ctx: &mut ReadContext<'_>) -> Result<Value, ValueRefusal> {
    let items = items.into_iter().map(|item| read_item(item, reading, ctx)).collect::<Result<Vec<_>, _>>()?;
    admit_each(items, ctx.omitted)
}

/// Reads one item the way `reading` names (see [`read_value`]), or `None` for a null item, which
/// [`admit_each`] leaves out, refusing an item that is there but reads as nothing.
///
/// A blank item never reaches a reading when the list was gathered (see
/// [`aggregate`](crate::reading::aggregate::aggregate)); the `json` reading text spelling `null` is
/// an item that is there but reads as nothing, so it refuses the list, quoting it.
///
/// # Errors
/// Returns the refusal of the reading, or of an item that reads as nothing (see
/// [`ValueRefusal::unreadable`]).
fn read_item(item: JsonValue, reading: ValueReading, ctx: &mut ReadContext<'_>) -> Result<Option<ReadValue>, ValueRefusal> {
    match read_value(item, reading, ctx)? {
        ValueRead::Read(read) => Ok(Some(read)),
        ValueRead::Absent(Absence::Null) => Ok(None),
        ValueRead::Absent(Absence::Blank(text)) => Err(ValueRefusal::unreadable(reading, &text)),
        ValueRead::Absent(Absence::SpelledNull) => Err(ValueRefusal::unreadable(reading, "null")),
    }
}

/// Admits the items read one way as the list, leaving out and counting each null item.
///
/// What the `object` and `json` readings keep as raw JSON is admitted as an item (see
/// [`Admission::into_item`](value_admission::Admission::into_item)).
///
/// # Errors
/// Returns [`ValueRefusal::UnusableValue`] quoting a list of only nulls, or an item that admits
/// nothing, as not [`RequiredValue::NonNull`](crate::reading::required_value::RequiredValue::NonNull).
fn admit_each(items: Vec<Option<ReadValue>>, omitted: &mut OmittedNulls) -> Result<Value, ValueRefusal> {
    if value_admission::only_nulls(items.iter(), Option::is_none) {
        return Err(value_admission::only_nulls_refusal(&JsonValue::from(items)));
    }

    items
        .into_iter()
        .filter_map(|item| match item {
            None => {
                omitted.array_items += 1;
                None
            }
            Some(ReadValue::Value(value)) => Some(Ok(value)),
            Some(ReadValue::Json(json)) => Some(value_admission::admit(json, omitted).into_item()),
        })
        .collect::<Result<Vec<Value>, ValueRefusal>>()
        .map(Value::Array)
}

#[cfg(test)]
mod tests {
    use crate::{
        conversion::value_reading::ValueReading,
        reading::{item_reading::read_each, read_context::ReadContext, required_value::RequiredValue, value_refusal::ValueRefusal},
    };
    use cassiopeia_geometry::policy::GeometryPolicy;
    use cassiopeia_ngsi_ld::value::{omitted_nulls::OmittedNulls, time_reading::TimeReading, types::Value};
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    /// What reading each of `items` the way `reading` names gave, with the nulls it left out.
    fn read(items: Vec<JsonValue>, reading: ValueReading) -> (Result<Value, ValueRefusal>, OmittedNulls) {
        let mut omitted = OmittedNulls::default();
        let read = read_each(
            items,
            reading,
            &mut ReadContext {
                policy: GeometryPolicy::default(),
                time: TimeReading::default(),
                omitted: &mut omitted,
            },
        );
        (read, omitted)
    }

    #[test]
    fn each_item_is_read_and_each_null_item_left_out_and_counted() {
        let (list, omitted) = read(vec![json!("5"), JsonValue::Null, json!(12)], ValueReading::Integer);

        assert_eq!(list, Ok(Value::try_from(json!([5, 12])).unwrap()));
        assert_eq!(omitted.array_items, 1);
    }

    #[test]
    fn an_item_the_reading_refuses_refuses_the_list_quoting_it() {
        assert_eq!(
            read(vec![json!("5"), json!("x")], ValueReading::Integer).0,
            Err(ValueRefusal::unusable(RequiredValue::Integer, "x"))
        );
    }

    #[test]
    fn a_blank_item_and_text_spelling_null_refuse_the_list() {
        assert_eq!(
            read(vec![json!(" ")], ValueReading::Float).0,
            Err(ValueRefusal::unusable(RequiredValue::Float, " "))
        );
        assert_eq!(
            read(vec![json!("null")], ValueReading::Json).0,
            Err(ValueRefusal::unusable(RequiredValue::Json, "null"))
        );
    }

    #[test]
    fn a_list_of_only_null_items_is_refused() {
        assert_eq!(
            read(vec![JsonValue::Null, JsonValue::Null], ValueReading::Boolean).0,
            Err(ValueRefusal::unusable(RequiredValue::NonNull, "[null,null]"))
        );
    }
}
