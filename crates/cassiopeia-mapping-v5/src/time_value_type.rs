use cassiopeia_ngsi_ld::{entity::value_type::ValueType, value::types::TemporalValueType};

/// The NGSI-LD core namespace the time data types are named in (ETSI GS CIM 009 v1.9.1 clause
/// 4.6.3).
const CORE_NAMESPACE: &str = "https://uri.etsi.org/ngsi-ld/";

/// The prefix the core context maps to the NGSI-LD core namespace.
const CORE_PREFIX: &str = "ngsi-ld:";

/// The time data type `value_type` names, in any spelling the core context expands to its core IRI:
/// the term, such as `DateTime`, the compact IRI `ngsi-ld:DateTime`, or the IRI
/// `https://uri.etsi.org/ngsi-ld/DateTime` (ETSI GS CIM 009 v1.9.1 clause 4.6.3).
#[must_use]
pub fn time_value_type(value_type: &ValueType) -> Option<TemporalValueType> {
    let text = value_type.as_str();
    let term = text.strip_prefix(CORE_NAMESPACE).or_else(|| text.strip_prefix(CORE_PREFIX)).unwrap_or(text);
    [TemporalValueType::DateTime, TemporalValueType::Date, TemporalValueType::Time]
        .into_iter()
        .find(|temporal| temporal.to_string() == term)
}

#[cfg(test)]
mod tests {
    use crate::time_value_type::time_value_type;
    use cassiopeia_ngsi_ld::{entity::value_type::ValueType, value::types::TemporalValueType};
    use pretty_assertions::assert_eq;

    fn of(text: &str) -> Option<TemporalValueType> {
        time_value_type(&ValueType::new(text).unwrap())
    }

    #[test]
    fn every_spelling_of_a_core_time_type_names_it() {
        for text in ["DateTime", "ngsi-ld:DateTime", "https://uri.etsi.org/ngsi-ld/DateTime"] {
            assert_eq!(of(text), Some(TemporalValueType::DateTime), "{text}");
        }
        assert_eq!(of("Date"), Some(TemporalValueType::Date));
        assert_eq!(of("ngsi-ld:Time"), Some(TemporalValueType::Time));
    }

    #[test]
    fn another_type_names_no_time() {
        for text in ["xsd:dateTime", "Text", "https://example.org/DateTime"] {
            assert_eq!(of(text), None, "{text}");
        }
    }
}
