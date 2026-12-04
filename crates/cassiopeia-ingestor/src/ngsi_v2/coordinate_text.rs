/// The greatest latitude, in degrees, either way of the equator.
const LATITUDE_BOUND: f64 = 90.0;

/// The greatest longitude, in degrees, either way of the prime meridian.
const LONGITUDE_BOUND: f64 = 180.0;

/// A point read from the coordinate text of a deprecated NGSI-v2 location: `"<latitude>, <longitude>"`.
///
/// The text gives the latitude first, where a `GeoJSON` position gives the longitude first (RFC 7946
/// section 3.1.1), so [`Coordinates::position`] swaps them. This is the syntax Orion reads such a
/// text by for its geographical queries (`src/lib/common/string.cpp`, Orion 4.7.0), each number
/// read as a decimal number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Coordinates {
    /// The latitude, finite and from -90 to 90.
    latitude: f64,
    /// The longitude, finite and from -180 to 180.
    longitude: f64,
}

impl Coordinates {
    /// The point `text` names: a latitude from -90 to 90, one comma, and a longitude from -180 to
    /// 180, with ASCII whitespace allowed around each number. `None` for any other text.
    pub(super) fn from_text(text: &str) -> Option<Coordinates> {
        let (latitude, longitude) = text.split_once(',')?;
        let latitude = degrees(latitude, LATITUDE_BOUND)?;
        let longitude = degrees(longitude, LONGITUDE_BOUND)?;
        Some(Coordinates { latitude, longitude })
    }

    /// The latitude, in degrees.
    pub(super) const fn latitude(self) -> f64 {
        self.latitude
    }

    /// The longitude, in degrees.
    pub(super) const fn longitude(self) -> f64 {
        self.longitude
    }

    /// The point as a `GeoJSON` position: the longitude, then the latitude.
    pub(super) const fn position(self) -> [f64; 2] {
        [self.longitude, self.latitude]
    }
}

/// The number of degrees `text` names, with ASCII whitespace around it, when it is no more than
/// `bound` either way of zero.
fn degrees(text: &str, bound: f64) -> Option<f64> {
    // Orion strips ASCII whitespace only, so a text with another space around a number is no point.
    let degrees: f64 = text.trim_ascii().parse().ok()?;
    // Rust reads `inf` and `NaN` as numbers, which name no place, and a NaN fails no range check.
    (degrees.is_finite() && degrees.abs() <= bound).then_some(degrees)
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::coordinate_text::Coordinates;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    /// The point `"40.4238, -3.7122"` names.
    const POINT: Coordinates = Coordinates {
        latitude: 40.4238,
        longitude: -3.7122,
    };

    #[test]
    fn a_text_gives_the_latitude_first() {
        assert_eq!(Coordinates::from_text("40.4238, -3.7122"), Some(POINT));
    }

    #[test]
    fn a_position_gives_the_longitude_first() {
        assert_eq!(json!(POINT.position()), json!([-3.7122, 40.4238]));
    }

    #[test]
    fn whitespace_around_each_number_is_allowed() {
        for text in [" 40.4238 ,  -3.7122 ", "40.4238,-3.7122", "\t40.4238,\n-3.7122"] {
            assert_eq!(Coordinates::from_text(text), Some(POINT), "{text:?}");
        }
    }

    #[test]
    fn the_poles_and_the_antimeridian_are_in_range() {
        for (text, latitude, longitude) in [("90, 180", 90.0, 180.0), ("-90, -180", -90.0, -180.0)] {
            assert_eq!(Coordinates::from_text(text), Some(Coordinates { latitude, longitude }), "{text}");
        }
    }

    #[test]
    fn a_text_that_is_not_two_numbers_in_range_gives_no_point() {
        for text in [
            "40.4238",
            "abc, def",
            "91, 0",
            "-91, 0",
            "0, 181",
            "0, -181",
            "40.0, -3.0, 5.0",
            "40.0 -3.0",
            ", -3.0",
            "40.0,",
            "inf, 0",
            "0, -inf",
            "NaN, 0",
            "0, nan",
            "40.4238,\u{a0}-3.7122",
            "",
        ] {
            assert_eq!(Coordinates::from_text(text), None, "{text:?}");
        }
    }
}
