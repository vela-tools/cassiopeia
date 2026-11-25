/// How a `GeoProperty` reads the coordinates of a geometry it builds from a `GeoJSON` object (RFC
/// 7946 clause 3.1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CoordinateReading {
    /// Each coordinate that is text is read as the number it spells, as a coordinate rendered from a
    /// template is text; one that spells no number leaves the geometry unreadable.
    FromText,
    /// Each coordinate is read as the number it already is.
    ///
    /// Exists for mapping format v4 only, and is removed with it.
    V4,
}
