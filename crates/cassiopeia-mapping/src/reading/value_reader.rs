use crate::{
    conversion::value_reading::ValueReading,
    reading::{
        identifier,
        json_text,
        read_context::ReadContext,
        required_value::RequiredValue,
        value_read::{Absence, ReadValue, ValueRead},
        value_refusal::ValueRefusal,
    },
};
use cassiopeia_geometry::{policy::GeometryPolicy, target::GeometryTarget};
use cassiopeia_ngsi_ld::value::{omitted_nulls::OmittedNulls, reported_text::is_blank, types::Value};
use serde_json::Value as JsonValue;

/// Reads one value, already merged from a declaration's parts, taken as one item of a list, or
/// handed to a reading filter, the way `reading` names, saying why when it carried nothing to read.
///
/// A null value carries nothing, and so does blank text under every reading but text and the value
/// as it is, which keep it as it is; the `json` reading reads text spelling `null` as the null it spells. The object and
/// JSON readings, and the reading of an array or object as it is, keep raw JSON with every null in
/// it, for the type holding it to admit. Every other reading builds a value, which holds no null
/// (ETSI GS CIM 009 v1.9.1 clause 4.5.0): a null nested in what it reads is left out and counted in
/// the context.
///
/// A temporal reading refuses text that reads as no date-time under the context's time reading; a boolean,
/// integer, or float reading refuses a value that spells no such scalar; the object and JSON
/// readings refuse text that does not read as the JSON they ask for, and the object reading any
/// other value that is no object; an identifier reading refuses a value that is not the identifier;
/// and a geometry reading refuses a value that spells no geometry, a geometry the declared type
/// cannot hold, or one this mapping did not authorise converting. The text reading, and the reading
/// of the value as it is, never refuse a value.
///
/// # Errors
/// Returns the [`ValueRefusal`] naming what the reading could not use.
pub fn read_value(value: JsonValue, reading: ValueReading, ctx: &mut ReadContext<'_>) -> Result<ValueRead, ValueRefusal> {
    let value = match value {
        JsonValue::Null => return Ok(ValueRead::Absent(Absence::Null)),
        JsonValue::String(text) if is_blank(&text) && !matches!(reading, ValueReading::Text | ValueReading::AsRead) => {
            return Ok(ValueRead::Absent(Absence::Blank(text)));
        }
        present @ (JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Array(_) | JsonValue::Object(_)) => present,
    };

    match reading {
        ValueReading::Object => Ok(ValueRead::Read(ReadValue::Json(JsonValue::Object(json_text::object_of(
            value,
            RequiredValue::JsonObject,
        )?)))),
        ValueReading::Json => Ok(match json_text::json_of(value)? {
            JsonValue::Null => ValueRead::Absent(Absence::SpelledNull),
            json @ (JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Array(_) | JsonValue::Object(_)) => {
                ValueRead::Read(ReadValue::Json(json))
            }
        }),
        ValueReading::Text => built(value, ctx.omitted, |value| Ok(Value::String(value.into_text()))),
        // Read as it is, an empty array or object carries nothing, as a field the record does not
        // carry, so the attribute is left out without a warning. Any other array or object is kept
        // with its nulls, as the object reading keeps one, so that the type admitting it can tell
        // one holding only nulls, which a Property refuses, from one it writes without them.
        ValueReading::AsRead => match value {
            JsonValue::Array(items) if items.is_empty() => Ok(ValueRead::Absent(Absence::Null)),
            JsonValue::Object(members) if members.is_empty() => Ok(ValueRead::Absent(Absence::Null)),
            container @ (JsonValue::Array(_) | JsonValue::Object(_)) => Ok(ValueRead::Read(ReadValue::Json(container))),
            scalar @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_)) => built(scalar, ctx.omitted, Ok),
        },
        ValueReading::Boolean => built(value, ctx.omitted, |value| found(value.to_boolean().map(Value::from), reading, &value)),
        ValueReading::Integer => built(value, ctx.omitted, |value| found(value.to_integer().map(Value::from), reading, &value)),
        ValueReading::Float => built(value, ctx.omitted, |value| {
            found(value.to_float().and_then(|float| Value::try_from(float).ok()), reading, &value)
        }),
        ValueReading::Temporal(kind) => {
            let time = ctx.time;
            built(value, ctx.omitted, |value| {
                found(value.to_temporal(kind, time).map(Value::Temporal), reading, &value)
            })
        }
        ValueReading::Identifier(identifier) => built(value, ctx.omitted, |value| identifier::read_identifier(&value, identifier).map(Value::from)),
        ValueReading::Geometry(target) => {
            let policy = ctx.policy;
            built(value, ctx.omitted, |value| any_geometry(&value, target, policy))
        }
    }
}

/// Builds a value from raw JSON the record carries, leaving out and counting every null nested in
/// it, and reads it through `read`.
///
/// # Errors
/// Returns the refusal `read` names.
fn built(value: JsonValue, omitted: &mut OmittedNulls, read: impl FnOnce(Value) -> Result<Value, ValueRefusal>) -> Result<ValueRead, ValueRefusal> {
    match Value::from_json(value, omitted) {
        Some(value) => Ok(ValueRead::Read(ReadValue::Value(read(value)?))),
        None => Ok(ValueRead::Absent(Absence::Null)),
    }
}

/// What `reading` found in `value`, or the refusal of the value when it found nothing (see
/// [`ValueRefusal::unreadable`]).
///
/// # Errors
/// Returns the refusal of the value under the reading, quoting it (see [`Value::quoted`]).
fn found(found: Option<Value>, reading: ValueReading, value: &Value) -> Result<Value, ValueRefusal> {
    found.ok_or_else(|| ValueRefusal::unreadable(reading, &value.quoted()))
}

/// Reads a value the record carries as the geometry `target` names, under `policy`, as a Value,
/// which may be any JSON object (ETSI GS CIM 009 v1.9.1 clause 4.5.2): a `GeometryCollection` (RFC
/// 7946 clause 3.1.8) is kept as its `GeoJSON` object when no conversion or target type was declared
/// (see [`Value::to_any_geometry`]). A geometry assembled from nested `mappings` is read here too, as
/// the one part the assembled object is.
///
/// # Errors
/// Returns the refusal of a value that spells no geometry (see [`ValueRefusal::unreadable`]), or
/// [`ValueRefusal::Geometry`] naming why the geometry it spells cannot become the declared type.
fn any_geometry(value: &Value, target: GeometryTarget, policy: GeometryPolicy) -> Result<Value, ValueRefusal> {
    found(value.to_any_geometry(target, &policy)?, ValueReading::Geometry(target), value)
}

#[cfg(test)]
mod tests {
    use crate::{
        conversion::value_reading::{IdentifierReading, ValueReading},
        reading::{
            read_context::ReadContext,
            required_value::RequiredValue,
            value_read::{Absence, ReadValue, ValueRead},
            value_reader::read_value,
            value_refusal::ValueRefusal,
        },
    };
    use cassiopeia_geometry::{policy::GeometryPolicy, target::GeometryTarget};
    use cassiopeia_ngsi_ld::value::{
        omitted_nulls::OmittedNulls,
        time_reading::TimeReading,
        types::{Number, Value},
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    /// What reading `value` the way `reading` names found, with the nulls it left out.
    fn read_counting(value: JsonValue, reading: ValueReading) -> (Result<ValueRead, ValueRefusal>, OmittedNulls) {
        let mut omitted = OmittedNulls::default();
        let read = read_value(
            value,
            reading,
            &mut ReadContext {
                policy: GeometryPolicy::default(),
                time: TimeReading::default(),
                omitted: &mut omitted,
            },
        );
        (read, omitted)
    }

    /// What reading `value` the way `reading` names found.
    fn read_one(value: JsonValue, reading: ValueReading) -> Result<ValueRead, ValueRefusal> {
        read_counting(value, reading).0
    }

    /// What a reading that built `value` found.
    fn built(value: Value) -> ValueRead {
        ValueRead::Read(ReadValue::Value(value))
    }

    #[test]
    fn read_as_it_is_an_empty_array_or_object_carries_nothing_and_any_other_value_keeps_its_type() {
        assert_eq!(read_one(json!([]), ValueReading::AsRead), Ok(ValueRead::Absent(Absence::Null)));
        assert_eq!(read_one(json!({}), ValueReading::AsRead), Ok(ValueRead::Absent(Absence::Null)));
        assert_eq!(read_one(json!(" "), ValueReading::AsRead), Ok(built(Value::String(" ".into()))));
        assert_eq!(read_one(json!(21.5), ValueReading::AsRead), Ok(built(Value::try_from(21.5).unwrap())));
        assert_eq!(read_one(json!(true), ValueReading::AsRead), Ok(built(Value::Boolean(true))));
    }

    #[test]
    fn read_as_it_is_an_array_or_object_holding_something_is_kept_with_every_null_and_counts_none() {
        for value in [json!({"m": null}), json!([null]), json!([1, {"a": null}])] {
            // The value is consumed by the reading and still needed to state what it reads as.
            let (read, omitted) = read_counting(value.clone(), ValueReading::AsRead);

            assert_eq!(read, Ok(ValueRead::Read(ReadValue::Json(value))));
            assert!(omitted.is_empty());
        }
    }

    #[test]
    fn reading_one_value_says_why_it_carried_nothing() {
        assert_eq!(read_one(JsonValue::Null, ValueReading::Integer), Ok(ValueRead::Absent(Absence::Null)));
        assert_eq!(
            read_one(json!(" "), ValueReading::Identifier(IdentifierReading::Iri)),
            Ok(ValueRead::Absent(Absence::Blank(" ".to_owned())))
        );
        assert_eq!(read_one(json!("null"), ValueReading::Json), Ok(ValueRead::Absent(Absence::SpelledNull)));
    }

    #[test]
    fn the_text_reading_keeps_blank_text_as_it_is() {
        assert_eq!(read_one(json!(" "), ValueReading::Text), Ok(built(Value::String(" ".into()))));
    }

    #[test]
    fn the_text_reading_writes_a_structured_value_as_its_json_text_without_its_nulls() {
        let (read, omitted) = read_counting(json!([1, null, {"a": null}]), ValueReading::Text);

        assert_eq!(read, Ok(built(Value::String("[1,{}]".into()))));
        assert_eq!(
            omitted,
            OmittedNulls {
                array_items: 1,
                object_members: 1,
            }
        );
    }

    #[test]
    fn the_scalar_readings_read_text_numbers_and_booleans() {
        assert_eq!(read_one(json!("21,5"), ValueReading::Float), Ok(built(Value::try_from(21.5).unwrap())));
        assert_eq!(read_one(json!("7.9"), ValueReading::Integer), Ok(built(Value::Number(Number::Integer(7)))));
        assert_eq!(read_one(json!(true), ValueReading::Integer), Ok(built(Value::Number(Number::Integer(1)))));
        assert_eq!(read_one(json!("Yes"), ValueReading::Boolean), Ok(built(Value::Boolean(true))));
        assert_eq!(read_one(json!(0), ValueReading::Boolean), Ok(built(Value::Boolean(false))));
    }

    #[test]
    fn a_scalar_reading_refuses_a_value_that_spells_no_such_scalar_quoting_it() {
        assert_eq!(
            read_one(json!(" abc "), ValueReading::Integer),
            Err(ValueRefusal::unusable(RequiredValue::Integer, "abc"))
        );
        assert_eq!(
            read_one(json!("maybe"), ValueReading::Boolean),
            Err(ValueRefusal::unusable(RequiredValue::Boolean, "maybe"))
        );
    }

    #[test]
    fn the_object_reading_refuses_text_spelling_null() {
        assert_eq!(
            read_one(json!("null"), ValueReading::Object),
            Err(ValueRefusal::unusable(RequiredValue::JsonObject, "null"))
        );
    }

    #[test]
    fn the_json_and_object_readings_keep_every_null() {
        assert_eq!(
            read_one(json!(r#"{"a":null}"#), ValueReading::Json),
            Ok(ValueRead::Read(ReadValue::Json(json!({"a": null}))))
        );
        assert_eq!(
            read_one(json!({"a": null}), ValueReading::Object),
            Ok(ValueRead::Read(ReadValue::Json(json!({"a": null}))))
        );
    }

    #[test]
    fn the_geometry_reading_keeps_a_geometry_and_refuses_a_value_that_spells_none() {
        let reading = ValueReading::Geometry(GeometryTarget::Preserve);

        assert!(matches!(
            read_one(json!({"type": "Point", "coordinates": [9.17, 45.47]}), reading),
            Ok(ValueRead::Read(ReadValue::Value(Value::Geospatial(_))))
        ));
        assert_eq!(
            read_one(json!("not a geometry"), reading),
            Err(ValueRefusal::unusable(RequiredValue::Geometry, "not a geometry"))
        );
    }
}
