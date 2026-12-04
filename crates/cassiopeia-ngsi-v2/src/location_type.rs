use strum::{Display, EnumString};

/// The type of an attribute that holds a location, as the broker names it.
///
/// An attribute's type parses into one of these when it is written exactly as the broker writes
/// it, since the broker compares types by their text: any other text, `Geo:Point` and `GEO:JSON`
/// among them, gives a parse error, and the attribute is no location. `geo:json` holds a `GeoJSON`
/// geometry (Orion's API specification, Orion 4.7.0, "Geospatial properties of entities"). The other
/// four hold coordinate texts, `"<latitude>, <longitude>"`, and have been deprecated since Orion
/// 3.10.0, which still accepts them and serves their values as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, EnumString)]
pub enum LocationType {
    /// `geo:json`: a `GeoJSON` geometry, or a `Feature` or `FeatureCollection` stored whole.
    #[strum(serialize = "geo:json")]
    GeoJson,
    /// `geo:point`: one coordinate text.
    #[strum(serialize = "geo:point")]
    GeoPoint,
    /// `geo:line`: an array of two or more coordinate texts, a `LineString`.
    #[strum(serialize = "geo:line")]
    GeoLine,
    /// `geo:box`: an array of two coordinate texts, the opposite corners of a box.
    #[strum(serialize = "geo:box")]
    GeoBox,
    /// `geo:polygon`: an array of four or more coordinate texts, a closed ring.
    #[strum(serialize = "geo:polygon")]
    GeoPolygon,
}

#[cfg(test)]
mod tests {
    use crate::location_type::LocationType;
    use pretty_assertions::assert_eq;
    use std::str::FromStr;

    const SERVED: [(&str, LocationType); 5] = [
        ("geo:json", LocationType::GeoJson),
        ("geo:point", LocationType::GeoPoint),
        ("geo:line", LocationType::GeoLine),
        ("geo:box", LocationType::GeoBox),
        ("geo:polygon", LocationType::GeoPolygon),
    ];

    #[test]
    fn each_location_type_parses_from_the_text_the_broker_serves() {
        for (text, location_type) in SERVED {
            assert_eq!(LocationType::from_str(text), Ok(location_type), "{text}");
        }
    }

    #[test]
    fn each_location_type_displays_as_the_broker_serves_it() {
        for (text, location_type) in SERVED {
            assert_eq!(location_type.to_string(), text);
        }
    }

    #[test]
    fn a_type_written_otherwise_is_no_location() {
        for text in ["Geo:Point", "GEO:JSON", "geo:Point", "geo:multipoint", "Point", "GeoProperty", " geo:point", ""] {
            assert!(LocationType::from_str(text).is_err(), "{text}");
        }
    }
}
