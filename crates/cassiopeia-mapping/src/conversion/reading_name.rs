use crate::template::filter::direct_filter::DirectFilter;
use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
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

/// Every reading, which a `Property` admits.
const EVERY_READING: [ReadingName; 10] = [
    ReadingName::String,
    ReadingName::Number,
    ReadingName::Integer,
    ReadingName::Boolean,
    ReadingName::Json,
    ReadingName::Array,
    ReadingName::Object,
    ReadingName::Iri,
    ReadingName::Urn,
    ReadingName::Geometry,
];

/// The readings a `ListProperty` applies to each item: every one but `array`.
const ITEM_READINGS: [ReadingName; 9] = [
    ReadingName::String,
    ReadingName::Number,
    ReadingName::Integer,
    ReadingName::Boolean,
    ReadingName::Json,
    ReadingName::Object,
    ReadingName::Iri,
    ReadingName::Urn,
    ReadingName::Geometry,
];

impl ReadingName {
    /// The readings an attribute of `kind` admits for `as`, in the order a list of them is written.
    #[must_use]
    pub const fn admitted_by(kind: NgsiLdAttributeKind) -> &'static [ReadingName] {
        match kind {
            NgsiLdAttributeKind::Property => &EVERY_READING,
            NgsiLdAttributeKind::ListProperty => &ITEM_READINGS,
            NgsiLdAttributeKind::JsonProperty => &[ReadingName::Json, ReadingName::Object, ReadingName::Array],
            NgsiLdAttributeKind::VocabProperty => &[ReadingName::Iri, ReadingName::Urn],
            NgsiLdAttributeKind::GeoProperty
            | NgsiLdAttributeKind::LanguageProperty
            | NgsiLdAttributeKind::Relationship
            | NgsiLdAttributeKind::ListRelationship => &[],
        }
    }

    /// The `as_*` filter that reads the value of one expression as this reading reads a value, such
    /// as `as_number` for `number`.
    #[must_use]
    pub const fn filter(self) -> DirectFilter {
        match self {
            ReadingName::String => DirectFilter::AsString,
            ReadingName::Number => DirectFilter::AsNumber,
            ReadingName::Integer => DirectFilter::AsInteger,
            ReadingName::Boolean => DirectFilter::AsBoolean,
            ReadingName::Json => DirectFilter::AsJson,
            ReadingName::Array => DirectFilter::AsArray,
            ReadingName::Object => DirectFilter::AsObject,
            ReadingName::Iri => DirectFilter::AsIri,
            ReadingName::Urn => DirectFilter::AsUrn,
            ReadingName::Geometry => DirectFilter::AsGeometry,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::conversion::reading_name::ReadingName;
    use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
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

    #[test]
    fn a_property_admits_every_reading_in_order() {
        assert_eq!(
            ReadingName::admitted_by(NgsiLdAttributeKind::Property),
            ReadingName::iter().collect::<Vec<_>>().as_slice()
        );
    }

    #[test]
    fn a_list_property_admits_every_reading_but_array() {
        assert_eq!(
            ReadingName::admitted_by(NgsiLdAttributeKind::ListProperty),
            ReadingName::iter()
                .filter(|reading| *reading != ReadingName::Array)
                .collect::<Vec<_>>()
                .as_slice()
        );
    }

    #[test]
    fn a_json_and_a_vocab_property_admit_their_own_readings() {
        assert_eq!(
            ReadingName::admitted_by(NgsiLdAttributeKind::JsonProperty),
            [ReadingName::Json, ReadingName::Object, ReadingName::Array]
        );
        assert_eq!(
            ReadingName::admitted_by(NgsiLdAttributeKind::VocabProperty),
            [ReadingName::Iri, ReadingName::Urn]
        );
    }

    #[test]
    fn a_geo_language_or_relationship_type_admits_no_reading() {
        for kind in [
            NgsiLdAttributeKind::GeoProperty,
            NgsiLdAttributeKind::LanguageProperty,
            NgsiLdAttributeKind::Relationship,
            NgsiLdAttributeKind::ListRelationship,
        ] {
            assert!(ReadingName::admitted_by(kind).is_empty(), "{kind}");
        }
    }

    #[test]
    fn every_reading_is_applied_by_the_as_filter_named_after_it() {
        for reading in ReadingName::iter() {
            assert_eq!(reading.filter().to_string(), format!("as_{reading}"), "{reading}");
        }
    }
}
