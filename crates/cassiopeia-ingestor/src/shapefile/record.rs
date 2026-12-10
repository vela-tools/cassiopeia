use crate::{
    number_text::json_number,
    shapefile::{
        decoded_fields::DecodedFields,
        error::ShapefileIngestError,
        stored_fields::{StoredField, StoredFields},
    },
    wgs84_geometry::wgs84_geometry_value,
};
use cassiopeia_common::collection::CollectionName;
use cassiopeia_crs::source::SourceCrs;
use cassiopeia_ir::record::Record;
use dbase::FieldValue;
use geo_types::Geometry;
use serde_json::{Map, Number, Value};
use shapefile::Shape;

/// Converts one shapefile feature (its geometry [`Shape`] and its `.dbf` attributes, as `dbase`
/// decodes them and as the file stores them) into a pipeline [`Record`] with the same shape the
/// `GeoJSON`/KML ingestors produce: a `properties` object, its fields in the order the table declares
/// them, plus a `geometry` `GeoJSON` value.
///
/// The geometry is reprojected onto EPSG:4326 via `crs` when a source CRS is known, so the emitted
/// `geometry` is a WGS84 lon/lat `GeoJSON` geometry as NGSI-LD `GeoProperty` values require (RFC 7946
/// clause 4). A [`Shape::NullShape`] contributes no `geometry` key.
///
/// # Errors
///
/// Returns [`ShapefileIngestError`] when the geometry cannot be converted from its shape kind or cannot
/// be reprojected to EPSG:4326.
pub fn shape_and_record_to_record(
    shape: Shape,
    decoded: DecodedFields,
    stored: StoredFields,
    crs: Option<&SourceCrs>,
    collection: Option<CollectionName>,
) -> Result<Record, ShapefileIngestError> {
    // Both hold the same record's fields in the order the table declares them, one entry per field.
    let properties: Map<String, Value> = decoded
        .into_iter()
        .zip(stored)
        .filter_map(|((name, value), stored)| field_value_to_json(value, &stored).map(|json| (name, json)))
        .collect();

    let mut data = Map::new();
    data.insert("properties".to_string(), Value::Object(properties));

    if let Some(geometry) = shape_to_geojson(shape, crs)? {
        data.insert("geometry".to_string(), geometry);
    }

    Ok(Record::new(collection, data))
}

/// Converts a shapefile geometry to a `GeoJSON` value, reprojecting to WGS84 when a source CRS is known.
///
/// Returns `None` for a null geometry, which has no `GeoJSON` equivalent.
fn shape_to_geojson(shape: Shape, crs: Option<&SourceCrs>) -> Result<Option<Value>, ShapefileIngestError> {
    if matches!(shape, Shape::NullShape) {
        return Ok(None);
    }

    let geometry = Geometry::<f64>::try_from(shape).map_err(ShapefileIngestError::Read)?;
    Ok(wgs84_geometry_value(geometry, crs)?)
}

/// Converts a `.dbf` field value to a JSON value, returning `None` for a null field so it is omitted.
///
/// A numeric (`N`) or float (`F`) field is read from the text it stores, which `stored` holds, by the
/// rule every source's numeric text follows: a whole number that fits an `i64` is an integer, with
/// every digit, and any other number the `f64` nearest its text. Dates and datetimes serialise to
/// ISO-8601 strings; the binary numeric kinds to JSON numbers. A non-finite number, which JSON cannot
/// represent, is dropped like a null.
fn field_value_to_json(value: FieldValue, stored: &StoredField) -> Option<Value> {
    match value {
        FieldValue::Character(text) => text.map(Value::String),
        FieldValue::Memo(text) => Some(Value::String(text)),
        // `dbase` parsed the same text into the value, so the text is numeric whenever there is one.
        FieldValue::Numeric(Some(_)) | FieldValue::Float(Some(_)) => stored.text().and_then(json_number).map(Value::Number),
        FieldValue::Numeric(None) | FieldValue::Float(None) => None,
        FieldValue::Double(number) | FieldValue::Currency(number) => Number::from_f64(number).map(Value::Number),
        FieldValue::Integer(number) => Some(Value::Number(Number::from(number))),
        FieldValue::Logical(flag) => flag.map(Value::Bool),
        FieldValue::Date(date) => date.map(|date| Value::String(format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day()))),
        FieldValue::DateTime(datetime) => {
            let date = datetime.date();
            let time = datetime.time();
            Some(Value::String(format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                date.year(),
                date.month(),
                date.day(),
                time.hours(),
                time.minutes(),
                time.seconds(),
            )))
        }
    }
}
