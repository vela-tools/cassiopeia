use crate::{
    conversion::value_reading::IdentifierReading,
    reading::{
        identifier::{Identifier, read_identifier},
        required_value::RequiredValue,
    },
};
use cassiopeia_ngsi_ld::{entity::attribute::vocab_term::VocabTerm, value::types::Value};
use compact_str::CompactString;

/// The vocab value `text` is, read as `reading` names, or what it had to be (ETSI GS CIM 009
/// v1.9.1 clause 4.5.20.2).
///
/// Without a reading, `text` is kept as written when it is a term, a compact IRI or an IRI, since
/// normalizing a compact IRI could change the prefix it names. Under a reading it must be the
/// identifier the reading names, and is written in its normal form.
///
/// # Errors
/// Returns [`RequiredValue::Vocab`] for text that is no vocab value, and [`RequiredValue::Iri`] or
/// [`RequiredValue::Urn`] for text that is not the identifier `reading` names.
pub fn read_vocab_value(text: &str, reading: Option<IdentifierReading>) -> Result<VocabTerm, RequiredValue> {
    let Some(reading) = reading else {
        return VocabTerm::new(text).map_err(|_| RequiredValue::Vocab);
    };
    let refused = match reading {
        IdentifierReading::Iri => RequiredValue::Iri,
        IdentifierReading::Urn => RequiredValue::Urn,
    };
    match read_identifier(&Value::String(CompactString::from(text)), reading) {
        Ok(Identifier::Iri(iri)) => Ok(VocabTerm::from(iri)),
        Ok(Identifier::Urn(urn)) => VocabTerm::new(urn.as_str()).map_err(|_| refused),
        Err(_) => Err(refused),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        conversion::value_reading::IdentifierReading,
        reading::{required_value::RequiredValue, vocab_value::read_vocab_value},
    };
    use pretty_assertions::assert_eq;

    fn read(text: &str, reading: Option<IdentifierReading>) -> Result<String, RequiredValue> {
        read_vocab_value(text, reading).map(|value| value.to_string())
    }

    #[test]
    fn without_a_reading_a_term_a_compact_iri_and_an_iri_are_kept_as_written() {
        for text in ["scheduled", "schema:Flight", "HTTP://Example.org:80"] {
            assert_eq!(read(text, None), Ok(text.to_owned()));
        }
        assert_eq!(read("two words", None), Err(RequiredValue::Vocab));
        assert_eq!(read("@id", None), Err(RequiredValue::Vocab));
    }

    #[test]
    fn under_a_reading_only_that_identifier_is_admitted_in_its_normal_form() {
        assert_eq!(
            read("HTTP://Example.org:80", Some(IdentifierReading::Iri)),
            Ok("http://example.org/".to_owned())
        );
        assert_eq!(read("URN:Ex:a", Some(IdentifierReading::Urn)), Ok("urn:ex:a".to_owned()));
        assert_eq!(read("not an iri", Some(IdentifierReading::Iri)), Err(RequiredValue::Iri));
        assert_eq!(read("scheduled", Some(IdentifierReading::Urn)), Err(RequiredValue::Urn));
    }
}
