use crate::ngsi_v2::{
    attribute_member::{TYPE_MEMBER, VALUE_MEMBER},
    coordinate_text::Coordinates,
};
use cassiopeia_geometry::geometry::NgsiLdGeometry;
use cassiopeia_ngsi_v2::location_type::LocationType;
use geojson::{Feature, GeoJson, GeometryValue};
use serde::Deserialize;
use serde_json::{Map, Value};

/// The member a `GeoJSON` `Feature` holds its geometry in (RFC 7946 section 3.2).
const FEATURE_GEOMETRY: &str = "geometry";

/// The member a `GeoJSON` `FeatureCollection` holds its features in (RFC 7946 section 3.3).
const FEATURES: &str = "features";

/// The fewest points a `geo:line` holds.
const LINE_POINTS: usize = 2;

/// The fewest points a `geo:polygon` holds: three corners and the first again.
const POLYGON_POINTS: usize = 4;

/// What an attribute of an entity is as a location.
#[derive(Debug, PartialEq)]
pub(super) enum LocationReading {
    /// The attribute's type is no location type, so it holds no location.
    NoLocation,
    /// The attribute is a location, and its value gives this `GeoJSON` geometry.
    Geometry(Value),
    /// The attribute is a location of this type whose value gives no geometry.
    Unreadable(LocationType),
}

/// What `attribute`, as the record's `attributes` holds it, is as a location.
///
/// The geometry is the one the broker itself makes of the value for its geographical queries, so a
/// mapping gets the geometry the broker searches by (`src/lib/mongoBackend/location.cpp`, Orion
/// 4.7.0). A metadata `ignoreType` changes nothing: it keeps the broker from indexing the attribute
/// as the entity's location, but the value is read by the same rules. An attribute without a value,
/// as one whose value was `null`, is a location that gives no geometry.
pub(super) fn location_reading(attribute: &Map<String, Value>) -> LocationReading {
    let Some(location_type) = attribute
        .get(TYPE_MEMBER)
        .and_then(Value::as_str)
        .and_then(|text| text.parse::<LocationType>().ok())
    else {
        return LocationReading::NoLocation;
    };
    match attribute.get(VALUE_MEMBER).and_then(|value| geometry(location_type, value)) {
        Some(geometry) => LocationReading::Geometry(geometry),
        None => LocationReading::Unreadable(location_type),
    }
}

/// The geometry a value of `location_type` gives, or `None` when it gives none.
fn geometry(location_type: LocationType, value: &Value) -> Option<Value> {
    let built = match location_type {
        LocationType::GeoJson => return served_geometry(value),
        LocationType::GeoPoint => GeometryValue::new_point(coordinates(value)?.position()),
        LocationType::GeoLine => line(value)?,
        LocationType::GeoPolygon => polygon(value)?,
        LocationType::GeoBox => bounding_box(value)?,
    };
    Some(Value::from(&built))
}

/// The geometry of a `geo:json` value, as served: the value when it is a geometry, the `geometry` of
/// a `Feature`, or that of the one feature of a `FeatureCollection`.
///
/// The broker serves a `Feature`, and a `FeatureCollection` of one feature, as that geometry, except
/// under the metadata `ignoreType`, which serves the value as stored (Orion's API specification,
/// Orion 4.7.0, "`GeoJSON`"). A `GeometryCollection`, which no `GeoProperty` holds (ETSI GS CIM 009
/// v1.9.1 clause 4.7), a `FeatureCollection` of more than one feature, a feature without a geometry,
/// a geometry that breaks the structural rules of RFC 7946 section 3.1, such as a `LineString` of one
/// position or a ring that is not closed, and anything that is no `GeoJSON` give none. The broker
/// checks none of this for an attribute under `ignoreType`. The value is checked and handed on as
/// served, since serialising what was read would turn a coordinate written as an integer into a
/// float.
fn served_geometry(value: &Value) -> Option<Value> {
    let (served, read) = match GeoJson::deserialize(value).ok()? {
        GeoJson::Geometry(geometry) => (value, geometry),
        GeoJson::Feature(feature) => (value.get(FEATURE_GEOMETRY)?, feature.geometry?),
        GeoJson::FeatureCollection(collection) => {
            let [Feature { geometry, .. }] = <[Feature; 1]>::try_from(collection.features).ok()?;
            (value.get(FEATURES)?.get(0)?.get(FEATURE_GEOMETRY)?, geometry?)
        }
    };
    NgsiLdGeometry::try_from(read).ok()?.validate_structure().ok()?;
    // The record holds the geometry beside the value it was read from.
    Some(served.clone())
}

/// The point a coordinate text gives, or `None` for a value that is no such text.
fn coordinates(value: &Value) -> Option<Coordinates> {
    value.as_str().and_then(Coordinates::from_text)
}

/// The points of an array of coordinate texts, in order, or `None` when the value is no array or
/// any of its items is no coordinate text.
fn points(value: &Value) -> Option<Vec<Coordinates>> {
    value.as_array()?.iter().map(coordinates).collect()
}

/// The `LineString` of a `geo:line`: two or more points, in order.
fn line(value: &Value) -> Option<GeometryValue> {
    let points = points(value)?;
    (points.len() >= LINE_POINTS).then(|| GeometryValue::new_line_string(points.into_iter().map(Coordinates::position)))
}

/// The `Polygon` of a `geo:polygon`: one ring of four or more points, the first and the last the
/// same point, in order.
///
/// The ring keeps the order served: a `GeoProperty` winds it by the right-hand rule when it is
/// written (RFC 7946 section 3.1.6).
fn polygon(value: &Value) -> Option<GeometryValue> {
    let ring = points(value)?;
    // The texts may differ where the numbers do not, as `"40.0, -3.0"` and `"40, -3"`.
    let closed = ring.first() == ring.last();
    (ring.len() >= POLYGON_POINTS && closed).then(|| GeometryValue::new_polygon([ring.into_iter().map(Coordinates::position)]))
}

/// The `Polygon` of a `geo:box`: exactly two points, opposite corners that share neither a latitude
/// nor a longitude, give the ring through the four corners from the lesser longitude and latitude,
/// as the broker builds it (`src/lib/mongoBackend/location.cpp`, Orion 4.7.0).
fn bounding_box(value: &Value) -> Option<GeometryValue> {
    let [first, second] = <[Coordinates; 2]>::try_from(points(value)?).ok()?;
    let (west, east) = (first.longitude().min(second.longitude()), first.longitude().max(second.longitude()));
    let (south, north) = (first.latitude().min(second.latitude()), first.latitude().max(second.latitude()));
    // Corners that share a latitude or a longitude are no box.
    (west < east && south < north).then(|| GeometryValue::new_polygon([[[west, south], [west, north], [east, north], [east, south], [west, south]]]))
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::location_reading::{LocationReading, location_reading};
    use cassiopeia_ngsi_v2::location_type::LocationType;
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};

    /// The `Feature` of the issue's tables, whose geometry is a `geo:json` Point.
    fn feature() -> Value {
        json!({"type": "Feature", "geometry": {"type": "Point", "coordinates": [-3.6823, 40.4215]}, "properties": {}})
    }

    /// What the attribute `attribute`, as the record's `attributes` holds it, is as a location.
    fn read(attribute: Value) -> LocationReading {
        let Value::Object(attribute) = attribute else {
            panic!("an attribute is an object");
        };
        location_reading(&attribute)
    }

    /// What an attribute of type `location_type` holding `value` is as a location.
    fn read_value(location_type: &str, value: Value) -> LocationReading {
        let mut attribute = Map::new();
        attribute.insert("type".to_owned(), Value::from(location_type));
        attribute.insert("value".to_owned(), value);
        location_reading(&attribute)
    }

    #[test]
    fn geo_json_gives_its_value() {
        let point = json!({"type": "Point", "coordinates": [-3.6823, 40.4215]});

        assert_eq!(read_value("geo:json", point.clone()), LocationReading::Geometry(point));
    }

    #[test]
    fn geo_json_is_handed_on_as_served() {
        let polygon = json!({"type": "Polygon", "coordinates": [[[14, 46], [15, 46], [15, 47], [14, 46]]], "bbox": [14, 46, 15, 47]});

        assert_eq!(read_value("geo:json", polygon.clone()), LocationReading::Geometry(polygon));
    }

    #[test]
    fn a_point_swaps_latitude_and_longitude() {
        assert_eq!(
            read_value("geo:point", json!("40.4238, -3.7122")),
            LocationReading::Geometry(json!({"type": "Point", "coordinates": [-3.7122, 40.4238]}))
        );
    }

    #[test]
    fn whitespace_around_coordinates_is_allowed() {
        for text in [" 40.4238 ,  -3.7122 ", "40.4238,-3.7122"] {
            assert_eq!(
                read_value("geo:point", json!(text)),
                LocationReading::Geometry(json!({"type": "Point", "coordinates": [-3.7122, 40.4238]})),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_line_keeps_the_order_of_its_points() {
        assert_eq!(
            read_value("geo:line", json!(["40.0, -3.0", "41.0, -4.0", "42.0, -5.0"])),
            LocationReading::Geometry(json!({"type": "LineString", "coordinates": [[-3.0, 40.0], [-4.0, 41.0], [-5.0, 42.0]]}))
        );
    }

    #[test]
    fn a_polygon_is_one_closed_ring() {
        assert_eq!(
            read_value("geo:polygon", json!(["40.0, -3.0", "41.0, -3.0", "41.0, -4.0", "40.0, -3.0"])),
            LocationReading::Geometry(json!({"type": "Polygon", "coordinates": [[[-3.0, 40.0], [-3.0, 41.0], [-4.0, 41.0], [-3.0, 40.0]]]}))
        );
    }

    #[test]
    fn a_ring_is_closed_by_equal_numbers_written_otherwise() {
        assert_eq!(
            read_value("geo:polygon", json!(["40.0, -3.0", "41.0, -3.0", "41.0, -4.0", " 40 ,-3"])),
            LocationReading::Geometry(json!({"type": "Polygon", "coordinates": [[[-3.0, 40.0], [-3.0, 41.0], [-4.0, 41.0], [-3.0, 40.0]]]}))
        );
    }

    #[test]
    fn a_box_is_the_polygon_through_its_corners() {
        let ring = json!({"type": "Polygon", "coordinates": [[[-4.0, 40.0], [-4.0, 41.0], [-3.0, 41.0], [-3.0, 40.0], [-4.0, 40.0]]]});

        for corners in [
            ["41.0, -3.0", "40.0, -4.0"],
            ["40.0, -4.0", "41.0, -3.0"],
            ["41.0, -4.0", "40.0, -3.0"],
            ["40.0, -3.0", "41.0, -4.0"],
        ] {
            assert_eq!(read_value("geo:box", json!(corners)), LocationReading::Geometry(ring.clone()), "{corners:?}");
        }
    }

    #[test]
    fn a_location_type_is_compared_exactly() {
        assert_eq!(read_value("Geo:Point", json!("40.0, -3.0")), LocationReading::NoLocation);
        assert_eq!(
            read_value("GEO:JSON", json!({"type": "Point", "coordinates": [-3.6823, 40.4215]})),
            LocationReading::NoLocation
        );
    }

    #[test]
    fn an_attribute_of_another_type_is_no_location() {
        for (attribute_type, value) in [("Number", json!(22)), ("Text", json!("40.0, -3.0")), ("StructuredValue", feature())] {
            assert_eq!(read_value(attribute_type, value), LocationReading::NoLocation, "{attribute_type}");
        }
    }

    #[test]
    fn ignore_type_changes_nothing() {
        let ignored = json!({"ignoreType": {"type": "Boolean", "value": true}});
        let point = json!({"type": "Point", "coordinates": [-3.6823, 40.4215]});

        assert_eq!(
            read(json!({"type": "geo:json", "value": point, "metadata": ignored})),
            LocationReading::Geometry(point)
        );
        assert_eq!(
            read(json!({"type": "geo:point", "value": "40.0, -3.0", "metadata": ignored})),
            LocationReading::Geometry(json!({"type": "Point", "coordinates": [-3.0, 40.0]}))
        );
        assert_eq!(
            read(json!({"type": "geo:point", "value": "91, 0", "metadata": ignored})),
            LocationReading::Unreadable(LocationType::GeoPoint)
        );
    }

    #[test]
    fn a_feature_gives_its_geometry() {
        assert_eq!(
            read_value("geo:json", feature()),
            LocationReading::Geometry(json!({"type": "Point", "coordinates": [-3.6823, 40.4215]}))
        );
    }

    #[test]
    fn a_feature_collection_of_one_feature_gives_its_geometry() {
        assert_eq!(
            read_value("geo:json", json!({"type": "FeatureCollection", "features": [feature()]})),
            LocationReading::Geometry(json!({"type": "Point", "coordinates": [-3.6823, 40.4215]}))
        );
    }

    #[test]
    fn unreadable_locations_have_no_geometry() {
        let unreadable = [
            ("geo:point", json!("40.4238")),
            ("geo:point", json!("abc, def")),
            ("geo:point", json!("91, 0")),
            ("geo:point", json!("0, 181")),
            ("geo:point", json!(5)),
            ("geo:line", json!(["40.0, -3.0"])),
            ("geo:polygon", json!(["40.0, -3.0", "41.0, -3.0", "40.0, -3.0"])),
            ("geo:polygon", json!(["40.0, -3.0", "41.0, -3.0", "41.0, -4.0", "40.0, -4.0"])),
            ("geo:box", json!(["40.0, -3.0", "41.0, -4.0", "42.0, -5.0"])),
            ("geo:box", json!(["40.0, -3.0", "40.0, -4.0"])),
            ("geo:json", json!({"type": "GeometryCollection", "geometries": []})),
            ("geo:json", json!({"type": "FeatureCollection", "features": [feature(), feature()]})),
            ("geo:json", json!("text")),
        ];
        for (attribute_type, value) in unreadable {
            let expected = LocationReading::Unreadable(attribute_type.parse().unwrap());

            assert_eq!(read_value(attribute_type, value.clone()), expected, "{attribute_type} {value}");
        }
        assert_eq!(read(json!({"type": "geo:json"})), LocationReading::Unreadable(LocationType::GeoJson), "null");
    }

    #[test]
    fn a_box_whose_corners_share_a_longitude_gives_no_geometry() {
        assert_eq!(
            read_value("geo:box", json!(["40.0, -3.0", "41.0, -3.0"])),
            LocationReading::Unreadable(LocationType::GeoBox)
        );
    }

    #[test]
    fn geo_json_that_breaks_the_structure_of_a_geometry_gives_no_geometry() {
        for value in [
            json!({"type": "Point", "coordinates": [-3.0]}),
            json!({"type": "LineString", "coordinates": [[-3.0, 40.0]]}),
            json!({"type": "Polygon", "coordinates": [[[-3, 40], [-4, 41], [-3, 41]]]}),
            json!({"type": "Polygon", "coordinates": [[[-3, 40], [-4, 41], [-3, 41], [-4, 40]]]}),
            json!({"type": "MultiLineString", "coordinates": [[[-3.0, 40.0]]]}),
        ] {
            assert_eq!(
                read_value("geo:json", value.clone()),
                LocationReading::Unreadable(LocationType::GeoJson),
                "{value}"
            );
        }
    }

    #[test]
    fn coordinates_that_are_not_finite_give_no_geometry() {
        for (attribute_type, value) in [
            ("geo:point", json!("inf, 0")),
            ("geo:point", json!("0, NaN")),
            ("geo:line", json!(["40.0, -3.0", "-inf, 0"])),
            ("geo:box", json!(["NaN, NaN", "40.0, -3.0"])),
        ] {
            assert_eq!(
                read_value(attribute_type, value.clone()),
                LocationReading::Unreadable(attribute_type.parse().unwrap()),
                "{attribute_type} {value}"
            );
        }
    }

    #[test]
    fn an_array_with_an_item_that_is_no_coordinate_text_gives_no_geometry() {
        for (attribute_type, value) in [
            ("geo:line", json!(["40.0, -3.0", 41])),
            ("geo:line", json!("40.0, -3.0")),
            ("geo:polygon", json!(["40.0, -3.0", "41.0, -3.0", ["41.0, -4.0"], "40.0, -3.0"])),
            ("geo:box", json!(["40.0, -3.0", null])),
        ] {
            assert_eq!(
                read_value(attribute_type, value.clone()),
                LocationReading::Unreadable(attribute_type.parse().unwrap()),
                "{attribute_type} {value}"
            );
        }
    }

    #[test]
    fn a_feature_without_a_geometry_object_gives_no_geometry() {
        for value in [
            json!({"type": "Feature", "geometry": null, "properties": {}}),
            json!({"type": "Feature", "properties": {}}),
            json!({"type": "Feature", "geometry": {"type": "GeometryCollection", "geometries": []}, "properties": {}}),
            json!({"type": "FeatureCollection", "features": []}),
            json!({"type": "Point"}),
        ] {
            assert_eq!(
                read_value("geo:json", value.clone()),
                LocationReading::Unreadable(LocationType::GeoJson),
                "{value}"
            );
        }
    }
}
