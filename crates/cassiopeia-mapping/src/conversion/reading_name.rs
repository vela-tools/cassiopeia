use strum::{Display, EnumIter, EnumString};

/// A reading as a mapping format v5 `as` directive names it, the same reading an `as_*` filter
/// applies inside a template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, EnumIter, EnumString)]
#[strum(serialize_all = "kebab-case")]
pub enum ReadingName {
    /// Text as it is, and any other value as its text.
    String,
    /// A finite number.
    Number,
    /// A 64-bit signed integer.
    Integer,
    /// A boolean.
    Boolean,
    /// The JSON text spells.
    Json,
    /// The parts gathered into one array.
    Array,
    /// A JSON object.
    Object,
    /// An absolute IRI, in its normal form.
    Iri,
    /// A URN, in its normal form.
    Urn,
    /// A `GeoJSON` geometry.
    Geometry,
}

#[cfg(test)]
mod tests {
    use crate::conversion::reading_name::ReadingName;
    use pretty_assertions::assert_eq;
    use std::str::FromStr;
    use strum::IntoEnumIterator;

    #[test]
    fn every_reading_is_named_by_its_lowercase_token() {
        assert_eq!(
            ReadingName::iter().map(|reading| reading.to_string()).collect::<Vec<_>>(),
            ["string", "number", "integer", "boolean", "json", "array", "object", "iri", "urn", "geometry"]
        );
        assert_eq!(ReadingName::from_str("number"), Ok(ReadingName::Number));
        assert!(ReadingName::from_str("float").is_err());
    }
}
