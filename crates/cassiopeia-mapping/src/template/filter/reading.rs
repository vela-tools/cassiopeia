//! How a reading filter, such as `as_number`, reads the value it is given.
//!
//! Each runs the reader of the `Property` reading it reads like (see [`read_value`]), under the
//! default geometry policy since a template declares none, so it gives what that reading reads and
//! refuses what it refuses.

use crate::{
    conversion::{property_conversion::PropertyConversion, value_reading::ValueReading},
    reading::{
        aggregate::aggregate,
        item_reading::read_each,
        read_context::ReadContext,
        value_admission::admit,
        value_reader::read_value,
        value_refusal::ValueRefusal,
    },
};
use cassiopeia_geometry::policy::GeometryPolicy;
use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
use serde_json::Value as JsonValue;

/// Reads `value` as a `Property` declaring `reading` reads it: one value item by item over an array
/// for a reading that finds no value in a whole array (see [`reads_each_item`]), and every part
/// gathered into one list for [`PropertyConversion::Array`].
///
/// # Errors
/// Returns the [`ValueRefusal`] of the value, or of the first item the reading refuses.
pub(crate) fn read_as(reading: PropertyConversion, value: JsonValue, omitted: &mut OmittedNulls) -> Result<JsonValue, ValueRefusal> {
    match reading {
        PropertyConversion::One(reading) if reads_each_item(reading) => read_items(value, reading, omitted),
        PropertyConversion::One(reading) => read_one(value, reading, omitted),
        PropertyConversion::Array => gather(value, omitted),
    }
}

/// Whether `reading` reads an array item by item, as a `ListProperty` declaring its transformation
/// reads its items: a scalar, temporal, or identifier reading, which finds no value in a whole
/// array. The text, as-read, object, JSON, and geometry readings read a whole array, as its text, as
/// itself, as a value that is no object, as itself, or as coordinates.
const fn reads_each_item(reading: ValueReading) -> bool {
    match reading {
        ValueReading::Boolean | ValueReading::Integer | ValueReading::Float | ValueReading::Temporal(_) | ValueReading::Identifier(_) => true,
        ValueReading::Text | ValueReading::AsRead | ValueReading::Object | ValueReading::Json | ValueReading::Geometry(_) => false,
    }
}

/// Reads `value` as one value, the way `reading` names, giving null when it carries nothing to
/// read, such as blank text under every reading but text.
///
/// # Errors
/// Returns the [`ValueRefusal`] of the value under the reading.
fn read_one(value: JsonValue, reading: ValueReading, omitted: &mut OmittedNulls) -> Result<JsonValue, ValueRefusal> {
    Ok(read_value(value, reading, &mut context(omitted))?
        .into_read()
        .map_or(JsonValue::Null, JsonValue::from))
}

/// Reads `value` the way `reading` names, reading an array item by item as a `ListProperty`
/// declaring that transformation reads its items (see [`read_each`]), and any other value as one
/// value (see [`read_one`]).
///
/// An array that gathers no item, such as one of only blank text, gives null.
///
/// # Errors
/// Returns the [`ValueRefusal`] of the value, or of the first item the reading refuses.
fn read_items(value: JsonValue, reading: ValueReading, omitted: &mut OmittedNulls) -> Result<JsonValue, ValueRefusal> {
    match value {
        array @ JsonValue::Array(_) => match aggregate([array]) {
            Some(items) => Ok(JsonValue::from(read_each(items, reading, &mut context(omitted))?)),
            None => Ok(JsonValue::Null),
        },
        other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Object(_)) => {
            read_one(other, reading, omitted)
        }
    }
}

/// Gathers `value` into one array as the `array` transformation gathers a `Property`'s parts (see
/// [`aggregate`]), and admits it as that `Property` admits it, without its nulls (see [`admit`]).
///
/// A value that gathers no item, or only an empty array, gives null.
///
/// # Errors
/// Returns the refusal of an array that held nothing but nulls.
fn gather(value: JsonValue, omitted: &mut OmittedNulls) -> Result<JsonValue, ValueRefusal> {
    let Some(items) = aggregate([value]) else {
        return Ok(JsonValue::Null);
    };

    Ok(admit(JsonValue::Array(items), omitted).into_value()?.map_or(JsonValue::Null, JsonValue::from))
}

/// The context a reading filter reads in: the lossless default geometry policy, and the count of
/// the nulls it leaves out.
fn context(omitted: &mut OmittedNulls) -> ReadContext<'_> {
    ReadContext {
        policy: GeometryPolicy::default(),
        omitted,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        conversion::value_reading::ValueReading,
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::filter::reading::{gather, read_items, read_one},
    };
    use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    #[test]
    fn one_value_is_read_as_its_transformation_reads_it() {
        let mut omitted = OmittedNulls::default();

        assert_eq!(read_one(json!("21,5"), ValueReading::Float, &mut omitted), Ok(json!(21.5)));
        assert_eq!(read_one(json!(""), ValueReading::Float, &mut omitted), Ok(JsonValue::Null));
        assert_eq!(read_one(json!(""), ValueReading::Text, &mut omitted), Ok(json!("")));
        assert_eq!(read_one(json!([1, null]), ValueReading::Text, &mut omitted), Ok(json!("[1]")));
        assert_eq!(omitted.array_items, 1);
    }

    #[test]
    fn an_array_is_read_item_by_item() {
        let mut omitted = OmittedNulls::default();

        assert_eq!(read_items(json!(["5", "", 12]), ValueReading::Integer, &mut omitted), Ok(json!([5, 12])));
        assert_eq!(
            read_items(json!(["5", "x"]), ValueReading::Integer, &mut omitted),
            Err(ValueRefusal::unusable(RequiredValue::Integer, "x"))
        );
        assert_eq!(read_items(json!(["", " "]), ValueReading::Integer, &mut omitted), Ok(JsonValue::Null));
        assert_eq!(read_items(json!("7"), ValueReading::Integer, &mut omitted), Ok(json!(7)));
    }

    #[test]
    fn gathering_splices_arrays_and_array_text_and_leaves_out_nulls() {
        let mut omitted = OmittedNulls::default();

        assert_eq!(gather(json!("[1,null,2]"), &mut omitted), Ok(json!([1, 2])));
        assert_eq!(gather(json!("BS IN"), &mut omitted), Ok(json!(["BS IN"])));
        assert_eq!(gather(json!(""), &mut omitted), Ok(JsonValue::Null));
        assert_eq!(gather(json!([]), &mut omitted), Ok(JsonValue::Null));
        assert_eq!(omitted.array_items, 1);
        assert_eq!(
            gather(json!([null, null]), &mut omitted),
            Err(ValueRefusal::unusable(RequiredValue::NonNull, "[null,null]"))
        );
    }
}
