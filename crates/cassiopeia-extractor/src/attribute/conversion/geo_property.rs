use crate::attribute::conversion::{attribute_conversion::AttributeConversion, part_merge::PartMerge, source_parts::SourceParts};
use cassiopeia_geometry::target::GeometryTarget;
use cassiopeia_mapping::{
    conversion::value_reading::ValueReading,
    reading::{read_context::ReadContext, value_refusal::ValueRefusal},
};
use cassiopeia_ngsi_ld::value::{omitted_nulls::OmittedNulls, types::Value};
use serde_json::{Number, Value as JsonValue};

/// A `GeoProperty`'s value, a `GeoJSON` geometry of one of the six types ETSI GS CIM 009 v1.9.1
/// clause 4.7.1 admits, built as the target names under the declaration's policy.
///
/// A `GeometryCollection` is none of the six, so it is refused unless the policy folds it into one
/// of them. Reading builds the geometry the type holds, so admitting keeps it as it is.
impl AttributeConversion for GeometryTarget {
    type Content = Value;
    type Reading = Value;

    fn read(self, parts: SourceParts, ctx: &mut ReadContext<'_>) -> Result<Option<Value>, ValueRefusal> {
        let Some(value) = PartMerge::Structured.merge(parts).and_then(|merged| Value::from_json(merged, ctx.omitted)) else {
            return Ok(None);
        };

        match value.to_geometry(self, &ctx.policy)? {
            Some(geometry) => Ok(Some(Value::Geospatial(Box::new(geometry)))),
            None => Err(ValueRefusal::unreadable(ValueReading::Geometry(self), &value.quoted())),
        }
    }

    fn admit(self, reading: Value, _omitted: &mut OmittedNulls) -> Result<Option<Value>, ValueRefusal> {
        Ok(Some(reading))
    }

    fn into_json(reading: Value) -> JsonValue {
        JsonValue::from(reading)
    }
}

/// A `GeoProperty`'s value read from a `GeoJSON` object whose coordinates are text, as a
/// coordinate rendered from a template is, built as the target names under the declaration's policy.
///
/// Each coordinate that is text is read as the number it spells, trimmed, before the geometry is
/// read as [`GeometryTarget`] reads it, so text that spells no number leaves the geometry unreadable
/// and a number outside WGS 84 is refused as any other coordinate is (RFC 7946 clause 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TextCoordinates(pub(crate) GeometryTarget);

impl AttributeConversion for TextCoordinates {
    type Content = Value;
    type Reading = Value;

    fn read(self, parts: SourceParts, ctx: &mut ReadContext<'_>) -> Result<Option<Value>, ValueRefusal> {
        self.0.read(parts.into_iter().map(numbered).collect(), ctx)
    }

    fn admit(self, reading: Value, omitted: &mut OmittedNulls) -> Result<Option<Value>, ValueRefusal> {
        self.0.admit(reading, omitted)
    }

    fn into_json(reading: Value) -> JsonValue {
        GeometryTarget::into_json(reading)
    }
}

/// `value`, a `GeoJSON` object, with every coordinate written as text read as the number it spells,
/// and coordinates written as JSON text decoded, in its own `coordinates` and in those of the
/// geometries a collection holds (RFC 7946 clause 3.1.1: positions are numbers).
fn numbered(value: JsonValue) -> JsonValue {
    let JsonValue::Object(mut object) = value else {
        return value;
    };
    if let Some(coordinates) = object.get_mut("coordinates") {
        numbered_coordinates(coordinates);
    }
    if let Some(JsonValue::Array(geometries)) = object.get_mut("geometries") {
        for geometry in geometries.iter_mut() {
            *geometry = numbered(geometry.take());
        }
    }
    JsonValue::Object(object)
}

/// Reads every coordinate of `coordinates` that is text as the number it spells, and text that is
/// the JSON of an array of coordinates, such as a ring a field holds, as that array, leaving text
/// that is neither as it is, for the geometry reading to refuse.
fn numbered_coordinates(coordinates: &mut JsonValue) {
    match coordinates {
        JsonValue::Array(items) => items.iter_mut().for_each(numbered_coordinates),
        JsonValue::String(text) => {
            if let Some(number) = text.trim().parse::<f64>().ok().and_then(Number::from_f64) {
                *coordinates = JsonValue::Number(number);
            } else if let Ok(decoded @ JsonValue::Array(_)) = serde_json::from_str::<JsonValue>(text) {
                *coordinates = decoded;
                numbered_coordinates(coordinates);
            }
        }
        JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Object(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute::conversion::{
        fixtures::{apply, converted, default_of},
        geo_property::numbered,
    };
    use cassiopeia_geometry::{error::GeometryError, geometry::NgsiLdGeometry, policy::GeometryPolicy, refusal::GeometryRefusal, strategy::ConversionStrategy};
    use cassiopeia_mapping::reading::{required_value::RequiredValue, value_refusal::ValueRefusal};
    use cassiopeia_ngsi_ld::{entity::attribute::NgsiLdAttributeKind, value::types::Value};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use smallvec::smallvec;

    #[test]
    fn coordinates_written_as_text_are_read_as_numbers_and_json_text_as_the_array_it_encodes() {
        assert_eq!(
            numbered(json!({ "type": "Point", "coordinates": ["16.37", " 48.2 "] })),
            json!({ "type": "Point", "coordinates": [16.37, 48.2] })
        );
        assert_eq!(
            numbered(json!({ "type": "Polygon", "coordinates": "[[[0,0],[1,0],[1,1],[0,0]]]" })),
            json!({ "type": "Polygon", "coordinates": [[[0, 0], [1, 0], [1, 1], [0, 0]]] })
        );
        assert_eq!(
            numbered(json!({ "type": "LineString", "coordinates": ["[0,\"1.5\"]", [2, 3]] })),
            json!({ "type": "LineString", "coordinates": [[0, 1.5], [2, 3]] })
        );
        assert_eq!(
            numbered(json!({ "type": "Point", "coordinates": ["east", "48.2"] })),
            json!({ "type": "Point", "coordinates": ["east", 48.2] })
        );
    }

    #[test]
    fn a_geojson_object_under_the_geo_property_default_is_kept_as_its_geometry() {
        let source = json!({"type": "Point", "coordinates": [14.5, 46.05]});
        let value = converted(smallvec![source], default_of(NgsiLdAttributeKind::GeoProperty), None);

        assert_eq!(
            value,
            Some(Value::Geospatial(Box::new(NgsiLdGeometry::Point {
                coordinates: [14.5, 46.05].into(),
            })))
        );
    }

    #[test]
    fn geojson_text_under_the_geo_property_default_is_read_as_its_geometry() {
        let source = json!(r#"{"type":"Point","coordinates":[14.5,46.05]}"#);
        let value = converted(smallvec![source], default_of(NgsiLdAttributeKind::GeoProperty), None);

        assert_eq!(
            value,
            Some(Value::Geospatial(Box::new(NgsiLdGeometry::Point {
                coordinates: [14.5, 46.05].into(),
            })))
        );
    }

    #[test]
    fn a_null_or_blank_part_under_the_geo_property_default_is_no_value_rather_than_a_refusal() {
        for part in [json!(""), json!("  "), json!(null)] {
            let value = converted(smallvec![part], default_of(NgsiLdAttributeKind::GeoProperty), None);

            assert_eq!(value, None, "{value:?}");
        }
    }

    #[test]
    fn a_value_spelling_no_geometry_under_the_geo_property_default_is_refused_quoting_it() {
        for (part, quoted) in [
            (json!("not geojson"), "not geojson"),
            (json!({"type": "Point"}), r#"{"type":"Point"}"#),
            (json!(42), "42"),
            (json!(true), "true"),
        ] {
            assert_eq!(
                apply(smallvec![part], default_of(NgsiLdAttributeKind::GeoProperty), None),
                Err(ValueRefusal::unusable(RequiredValue::Geometry, quoted)),
                "{quoted}"
            );
        }
    }

    #[test]
    fn the_geo_property_default_applies_the_declared_geometry_policy() {
        let source = json!({
            "type": "Polygon",
            "coordinates": [[[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0], [0.0, 0.0]]],
        });
        let policy = GeometryPolicy::builder().convert(Some(ConversionStrategy::Centroid)).build();
        let value = converted(smallvec![source], default_of(NgsiLdAttributeKind::GeoProperty), Some(&policy));

        assert_eq!(
            value,
            Some(Value::Geospatial(Box::new(NgsiLdGeometry::Point {
                coordinates: [1.0, 1.0].into(),
            })))
        );
    }

    #[test]
    fn a_source_geometry_collection_under_the_geo_property_default_is_refused() {
        let source = json!({"type": "GeometryCollection", "geometries": []});

        assert_eq!(
            apply(smallvec![source], default_of(NgsiLdAttributeKind::GeoProperty), None),
            Err(ValueRefusal::Geometry(GeometryRefusal::Inadmissible(GeometryError::GeometryCollection)))
        );
    }
}
