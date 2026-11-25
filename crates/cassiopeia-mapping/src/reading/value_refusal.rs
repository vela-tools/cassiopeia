use crate::{
    conversion::value_reading::{IdentifierReading, ValueReading},
    reading::required_value::RequiredValue,
};
use cassiopeia_geometry::refusal::GeometryRefusal;
use cassiopeia_ngsi_ld::value::json_payload_error::JsonPayloadError;
use thiserror::Error;

/// Why a declaration, or a reading filter, could not take the value it read.
///
/// No refusal fails the record. A declaration's refusal drops the attribute, the entity is still
/// emitted, and the run names what it lost. A reading filter's refusal fails its template, which
/// costs what a template failure costs where the template sits. The refusals share one type because
/// they arrive from one place (reading a value the way a transformation reads it) and are told apart
/// again where each is bound to the sink that gathers it.
#[derive(Clone, Debug, Error, PartialEq)]
pub enum ValueRefusal {
    /// The source carried a geometry the declared type cannot hold, one this mapping did not
    /// authorise converting, or one with a position outside WGS 84.
    #[error(transparent)]
    Geometry(#[from] GeometryRefusal),
    /// A `JsonProperty`'s source was not "a raw JSON object (or array of objects)" (ETSI GS CIM 009
    /// v1.9.1 clause 4.5.24.2).
    #[error(transparent)]
    JsonPayload(#[from] JsonPayloadError),
    /// The source carried text that reads as no supported spelling of a date-time.
    #[error("`{text}` reads as no supported spelling of a date-time")]
    UnreadableTimestamp {
        /// The text that would not read, quoted back so a mapping author can see its shape.
        text: Box<str>,
    },
    /// The source carried a value the declaration cannot use: a value the `boolean`, `integer`, or
    /// `float` transformation finds no such scalar in, text that is no IRI for a `VocabProperty`,
    /// anything but tagged text for a `LanguageProperty`, text the `json` transformation cannot
    /// read, a value the `object` transformation finds no object in, an object assembled from
    /// nested `mappings` that a geometry transformation finds no geometry in, or an object or array
    /// holding nothing but nulls for a `Property` or a `ListProperty`.
    #[error("`{text}` is not {required}")]
    UnusableValue {
        /// What the kind or transformation needed the value to be.
        required: RequiredValue,
        /// The value that could not be used, quoted back so a mapping author can see its shape.
        text: Box<str>,
    },
}

impl ValueRefusal {
    /// The refusal of a value that is not the `required` one, quoting the text it was met with.
    #[must_use]
    pub fn unusable(required: RequiredValue, text: &str) -> ValueRefusal {
        ValueRefusal::UnusableValue {
            required,
            text: Box::from(text),
        }
    }

    /// The refusal of a value that is there but that `reading` could not read, quoting the text it
    /// was met with, under what the reading requires.
    ///
    /// A temporal reading names an unreadable timestamp. The text reading, and the reading of the
    /// value as it is, read every value, so a value they found nothing in can only have held nothing
    /// but null.
    #[must_use]
    pub fn unreadable(reading: ValueReading, text: &str) -> ValueRefusal {
        let required = match reading {
            ValueReading::Temporal(_) => return ValueRefusal::UnreadableTimestamp { text: Box::from(text) },
            ValueReading::Boolean => RequiredValue::Boolean,
            ValueReading::Integer => RequiredValue::Integer,
            ValueReading::Float => RequiredValue::Float,
            ValueReading::Object => RequiredValue::JsonObject,
            ValueReading::Json => RequiredValue::Json,
            ValueReading::Geometry(_) => RequiredValue::Geometry,
            ValueReading::Identifier(IdentifierReading::Iri) => RequiredValue::Iri,
            ValueReading::Identifier(IdentifierReading::Urn) => RequiredValue::Urn,
            ValueReading::Text | ValueReading::AsRead => RequiredValue::NonNull,
        };

        ValueRefusal::unusable(required, text)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        conversion::value_reading::{IdentifierReading, ValueReading},
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
    };
    use cassiopeia_geometry::{error::GeometryError, refusal::GeometryRefusal, target::GeometryTarget};
    use cassiopeia_ngsi_ld::value::{
        json_payload_error::{JsonPayloadError, JsonShape},
        types::TemporalValueType,
    };
    use pretty_assertions::assert_eq;

    #[test]
    fn a_geometry_refusal_converts_into_a_refusal() {
        assert_eq!(
            ValueRefusal::from(GeometryRefusal::from(GeometryError::GeometryCollection)),
            ValueRefusal::Geometry(GeometryRefusal::Inadmissible(GeometryError::GeometryCollection))
        );
    }

    #[test]
    fn an_unusable_refusal_quotes_the_text_it_was_met_with() {
        assert_eq!(
            ValueRefusal::unusable(RequiredValue::Json, "{not json"),
            ValueRefusal::UnusableValue {
                required: RequiredValue::Json,
                text: Box::from("{not json"),
            }
        );
    }

    #[test]
    fn a_json_payload_error_converts_into_a_refusal() {
        let error = JsonPayloadError::NotAnObject { found: JsonShape::Number };

        assert_eq!(ValueRefusal::from(error), ValueRefusal::JsonPayload(error));
    }

    #[test]
    fn each_reading_refuses_under_what_it_requires() {
        for (reading, required) in [
            (ValueReading::Boolean, RequiredValue::Boolean),
            (ValueReading::Integer, RequiredValue::Integer),
            (ValueReading::Float, RequiredValue::Float),
            (ValueReading::Object, RequiredValue::JsonObject),
            (ValueReading::Json, RequiredValue::Json),
            (ValueReading::Geometry(GeometryTarget::Preserve), RequiredValue::Geometry),
            (ValueReading::Identifier(IdentifierReading::Iri), RequiredValue::Iri),
            (ValueReading::Identifier(IdentifierReading::Urn), RequiredValue::Urn),
            (ValueReading::Text, RequiredValue::NonNull),
        ] {
            assert_eq!(ValueRefusal::unreadable(reading, "x"), ValueRefusal::unusable(required, "x"), "{reading:?}");
        }
    }

    #[test]
    fn a_temporal_reading_refuses_as_an_unreadable_timestamp() {
        assert_eq!(
            ValueRefusal::unreadable(ValueReading::Temporal(TemporalValueType::Date), "nope"),
            ValueRefusal::UnreadableTimestamp { text: Box::from("nope") }
        );
    }

    #[test]
    fn a_refusal_names_the_value_and_what_it_had_to_be() {
        assert_eq!(ValueRefusal::unusable(RequiredValue::Integer, "abc").to_string(), "`abc` is not an integer");
        assert_eq!(
            ValueRefusal::UnreadableTimestamp { text: Box::from("noon") }.to_string(),
            "`noon` reads as no supported spelling of a date-time"
        );
        assert_eq!(
            ValueRefusal::from(GeometryRefusal::from(GeometryError::UnclosedRing)).to_string(),
            GeometryError::UnclosedRing.to_string()
        );
    }
}
