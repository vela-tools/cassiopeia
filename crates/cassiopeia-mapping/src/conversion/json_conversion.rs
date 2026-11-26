use crate::conversion::reading_name::ReadingName;

/// How a `JsonProperty` builds its `json` member, "a raw JSON object (or array of objects)" (ETSI GS
/// CIM 009 v1.9.1 clause 4.5.24.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JsonConversion {
    /// Text read as the JSON it is written as, and any other value, such as the object nested
    /// `mappings` assemble, as it is: the `json` transformation, and what a `JsonProperty` naming no
    /// transformation takes, since its `json` member never holds text.
    Json,
    /// A JSON object, or one read from its JSON text, the `object` transformation.
    Object,
    /// Every source part gathered into one JSON array, the `array` transformation.
    Array,
}

impl JsonConversion {
    /// How a `JsonProperty` reads its `json`: as `reading` names, or as JSON, decoding text.
    #[must_use]
    pub const fn named(reading: Option<ReadingName>) -> JsonConversion {
        match reading {
            Some(ReadingName::Object) => JsonConversion::Object,
            Some(ReadingName::Array) => JsonConversion::Array,
            Some(
                ReadingName::Json
                | ReadingName::String
                | ReadingName::Number
                | ReadingName::Integer
                | ReadingName::Boolean
                | ReadingName::Iri
                | ReadingName::Urn
                | ReadingName::Geometry,
            )
            | None => JsonConversion::Json,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::conversion::{json_conversion::JsonConversion, reading_name::ReadingName};
    use pretty_assertions::assert_eq;

    #[test]
    fn no_reading_reads_json_decoding_text() {
        assert_eq!(JsonConversion::named(None), JsonConversion::Json);
    }

    #[test]
    fn the_object_and_array_readings_read_their_own_shape() {
        assert_eq!(JsonConversion::named(Some(ReadingName::Object)), JsonConversion::Object);
        assert_eq!(JsonConversion::named(Some(ReadingName::Array)), JsonConversion::Array);
    }
}
