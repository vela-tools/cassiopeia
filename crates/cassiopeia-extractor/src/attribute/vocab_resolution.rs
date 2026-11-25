use crate::attribute::{resolution_context::ResolutionContext, resolution_error::Result, timestamp_filing::TimestampFiling, value_resolution::bind_refusal};
use cassiopeia_mapping::{
    conversion::value_reading::IdentifierReading,
    document::{template_form::Compiled, vocab_template::VocabTemplate},
    reading::{
        identifier::{self, Identifier},
        required_value::RequiredValue,
    },
    template::uri::uri_failure::UriFailure,
};
use cassiopeia_ngsi_ld::{
    entity::{attribute::vocab_term::VocabTerm, name::NameBuf},
    value::types::Value,
};
use compact_str::CompactString;
use std::result;
use vec1::Vec1;

/// The values the `vocab` of the `VocabProperty` `name` declares for the record, in order, or `None`
/// when it gives none or one of them is unusable (ETSI GS CIM 009 v1.9.1 clause 4.5.20.2).
///
/// A literal is the value it was checked to be when the mapping loaded. A template's rendered text
/// is read as a term, a compact IRI or an IRI, or, under `reading`, as the identifier it names, in
/// its normal form. A template that renders nothing gives no value, and with none given the
/// attribute is left out, with no warning. Text that is no such value, a value that is no text
/// inserted into the template, and text a section's filter refuses each lose the attribute and are
/// recorded.
///
/// # Errors
/// Returns [`ResolutionError::Template`](crate::attribute::resolution_error::ResolutionError::Template)
/// when a template fails to render.
pub(crate) fn read_vocab(
    ctx: &ResolutionContext,
    name: &NameBuf,
    terms: &Vec1<VocabTemplate<Compiled>>,
    reading: Option<IdentifierReading>,
) -> Result<Option<Vec1<VocabTerm>>> {
    let mut values = Vec::with_capacity(terms.len());
    for term in terms {
        let template = match term {
            // Every entity of the mapping holds its own copy of the literal value.
            VocabTemplate::Literal(literal) => {
                values.push(literal.clone());
                continue;
            }
            VocabTemplate::Template(template) => template,
        };
        let text = match ctx.resolver.resolve_uri_text(template, ctx.input) {
            Ok(None) => continue,
            Ok(Some(text)) => text,
            Err(UriFailure::Template(error)) => return Err(error.into()),
            Err(UriFailure::NotText { shape, .. }) => {
                ctx.dropped
                    .unusable_values
                    .record(ctx.path_of(name), RequiredValue::UriText, &shape.to_string());
                return Ok(None);
            }
            Err(UriFailure::SectionRefused { refusal, .. }) => {
                bind_refusal::<()>(ctx, name, Err(refusal), TimestampFiling::Value);
                return Ok(None);
            }
            Err(UriFailure::Invalid(invalid)) => invalid.text().to_owned(),
        };
        match vocab_value(&text, reading) {
            Ok(value) => values.push(value),
            Err(required) => {
                ctx.dropped.unusable_values.record(ctx.path_of(name), required, &text);
                return Ok(None);
            }
        }
    }
    Ok(Vec1::try_from_vec(values).ok())
}

/// The vocabulary value `text` is, read as `reading` names, or what it had to be.
fn vocab_value(text: &str, reading: Option<IdentifierReading>) -> result::Result<VocabTerm, RequiredValue> {
    let Some(reading) = reading else {
        return VocabTerm::new(text).map_err(|_| RequiredValue::Vocab);
    };
    let refused = match reading {
        IdentifierReading::Iri => RequiredValue::Iri,
        IdentifierReading::Urn => RequiredValue::Urn,
    };
    match identifier::read_identifier(&Value::String(CompactString::from(text)), reading) {
        Ok(Identifier::Iri(iri)) => Ok(VocabTerm::from(iri)),
        Ok(Identifier::Urn(urn)) => VocabTerm::new(urn.as_str()).map_err(|_| refused),
        Err(_) => Err(refused),
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute::{
        declared_value::DeclaredValue,
        resolution_fixture::{Resolution, name},
        vocab_resolution::read_vocab,
    };
    use cassiopeia_batch_sink::batch_sink::BatchSink;
    use cassiopeia_mapping::reading::required_value::RequiredValue;
    use cassiopeia_ngsi_ld::entity::attribute::vocab_term::VocabTerm;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    /// The values the `vocab` of the mapping format v5 `VocabProperty` `attribute` gives for `record`,
    /// as text, and what was recorded unusable, as what was required and the value quoted.
    fn read(attribute: &str, record: JsonValue) -> (Option<Vec<String>>, Vec<(RequiredValue, String)>) {
        let resolution = Resolution::v5(attribute, record);
        let DeclaredValue::Vocab { terms, reading } = resolution.declared() else {
            panic!("expected a vocab declaration");
        };
        let values = read_vocab(&resolution.context(), &name("value"), terms, reading)
            .unwrap()
            .map(|values| values.iter().map(VocabTerm::to_string).collect());
        let unusable = BatchSink::from(resolution.dropped.unusable_values)
            .into_entries()
            .map(|(unusable, record)| (unusable.required, record.example.to_string()))
            .collect();
        (values, unusable)
    }

    #[test]
    fn literals_and_rendered_terms_are_kept_in_order_and_a_template_rendering_nothing_gives_none() {
        let (values, unusable) = read(
            r#"{ type: "VocabProperty", vocab: ["scheduled", "{{ c }}", "{{ missing }}"] }"#,
            json!({ "c": "schema:Flight" }),
        );
        assert_eq!(values, Some(vec!["scheduled".to_owned(), "schema:Flight".to_owned()]));
        assert_eq!(unusable, []);
    }

    #[test]
    fn a_value_inserted_into_a_composite_vocab_is_encoded() {
        let (values, _) = read(
            r#"{ type: "VocabProperty", vocab: "https://wiki.openstreetmap.org/wiki/Tag:amenity={{ a }}" }"#,
            json!({ "a": "ice cream" }),
        );
        assert_eq!(values, Some(vec!["https://wiki.openstreetmap.org/wiki/Tag:amenity=ice%20cream".to_owned()]));
    }

    #[test]
    fn under_the_iri_reading_a_value_is_written_in_its_normal_form() {
        let (values, _) = read(
            r#"{ type: "VocabProperty", vocab: "{{ w }}", as: "iri" }"#,
            json!({ "w": "HTTP://Example.org/a" }),
        );
        assert_eq!(values, Some(vec!["http://example.org/a".to_owned()]));
    }

    #[test]
    fn text_that_is_no_vocab_value_or_no_iri_loses_the_attribute_quoting_it() {
        let attribute = r#"{ type: "VocabProperty", vocab: "{{ c }}" }"#;
        assert_eq!(
            read(attribute, json!({ "c": "two words" })),
            (None, vec![(RequiredValue::Vocab, "two words".to_owned())])
        );
        assert_eq!(read(attribute, json!({ "c": "@id" })), (None, vec![(RequiredValue::Vocab, "@id".to_owned())]));
        assert_eq!(
            read(r#"{ type: "VocabProperty", vocab: "{{ c }}", as: "iri" }"#, json!({ "c": "not an iri" })),
            (None, vec![(RequiredValue::Iri, "not an iri".to_owned())])
        );
    }

    #[test]
    fn a_value_that_is_no_text_loses_the_attribute_naming_its_shape() {
        let (values, unusable) = read(r#"{ type: "VocabProperty", vocab: "{{ c }}" }"#, json!({ "c": true }));
        assert_eq!(values, None);
        assert_eq!(unusable.len(), 1);
        assert_eq!(unusable[0].0, RequiredValue::UriText);
    }
}
