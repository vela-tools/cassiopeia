use crate::attribute::conversion::{attribute_conversion::AttributeConversion, source_parts::SourceParts, value_reading};
use cassiopeia_mapping::{
    conversion::value_reading::IdentifierReading,
    reading::{identifier::Identifier, read_context::ReadContext, required_value::RequiredValue, value_refusal::ValueRefusal},
};
use cassiopeia_ngsi_ld::{entity::attribute::vocab_term::VocabTerm, value::omitted_nulls::OmittedNulls};
use iri_rs::IriBuf;
use serde_json::Value as JsonValue;
use vec1::Vec1;

/// The IRI a `VocabProperty`'s `vocab` member names (ETSI GS CIM 009 v1.9.1 clause 4.5.20), read
/// from the parts as a `Property` reads the identifier the reading names, and written in its normal
/// form (see [`value_reading::read_identifier`]).
///
/// A null or blank value is one the record does not carry, so it yields no IRI rather than a
/// refusal; text that is not the identifier is refused quoting it, and any other value as its
/// rendering. A URN is an absolute IRI (RFC 8141 clause 2 and RFC 3987 clause 2.2), so admitting
/// writes it as the IRI the type holds, the one vocabulary value of the attribute.
impl AttributeConversion for IdentifierReading {
    type Content = Vec1<VocabTerm>;
    type Reading = Identifier;

    fn read(self, parts: SourceParts, ctx: &mut ReadContext<'_>) -> Result<Option<Identifier>, ValueRefusal> {
        value_reading::read_identifier(parts, self, ctx.omitted)
    }

    /// # Errors
    /// Returns [`ValueRefusal::UnusableValue`] quoting a URN that `iri-rs`, which parses IRIs
    /// apart from the URN parser, does not read as an IRI, as not [`RequiredValue::Iri`].
    fn admit(self, reading: Identifier, _omitted: &mut OmittedNulls) -> Result<Option<Vec1<VocabTerm>>, ValueRefusal> {
        let iri = match reading {
            Identifier::Iri(iri) => iri,
            Identifier::Urn(urn) => IriBuf::new(urn.to_string()).map_err(|_| ValueRefusal::unusable(RequiredValue::Iri, urn.as_str()))?,
        };
        Ok(Some(Vec1::new(VocabTerm::from(iri))))
    }

    fn into_json(reading: Identifier) -> JsonValue {
        JsonValue::from(reading)
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute::conversion::fixtures::{apply, declared, default_of, member};
    use cassiopeia_ir::attribute_content::AttributeContent;
    use cassiopeia_mapping::{
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        transformation::Transformation,
    };
    use cassiopeia_ngsi_ld::entity::attribute::{NgsiLdAttributeKind, vocab_term::VocabTerm};

    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use smallvec::smallvec;

    fn vocab(part: JsonValue) -> Result<Option<AttributeContent>, ValueRefusal> {
        apply(smallvec![part], default_of(NgsiLdAttributeKind::VocabProperty), None)
    }

    fn content(iri: &str) -> AttributeContent {
        AttributeContent::Vocab(vec1::vec1![VocabTerm::new(iri).unwrap()])
    }

    #[test]
    fn a_vocab_property_reads_its_iri_by_default() {
        assert_eq!(
            vocab(json!("https://example.org/level/high")),
            Ok(Some(content("https://example.org/level/high")))
        );
    }

    #[test]
    fn a_vocab_property_writes_its_iri_normalized() {
        assert_eq!(
            vocab(json!(" HTTPS://Example.org/level/high ")),
            Ok(Some(content("https://example.org/level/high")))
        );
    }

    #[test]
    fn a_vocab_property_refuses_text_that_is_no_iri() {
        assert_eq!(vocab(json!("not an iri")), Err(ValueRefusal::unusable(RequiredValue::Iri, "not an iri")));
        assert_eq!(vocab(json!(12)), Err(ValueRefusal::unusable(RequiredValue::Iri, "12")));
    }

    #[test]
    fn urn_on_a_vocab_property_admits_only_a_urn() {
        let urn = declared(NgsiLdAttributeKind::VocabProperty, Transformation::Urn);

        assert_eq!(
            apply(smallvec![json!("urn:ngsi-ld:vocab:electricMicrobus")], urn, None),
            Ok(Some(content("urn:ngsi-ld:vocab:electricMicrobus")))
        );
        assert_eq!(
            apply(smallvec![json!("https://x.org")], urn, None),
            Err(ValueRefusal::unusable(RequiredValue::Urn, "https://x.org"))
        );
    }

    #[test]
    fn an_absent_vocab_source_is_absent() {
        for part in [json!(""), json!("   "), JsonValue::Null] {
            assert_eq!(vocab(part), Ok(None));
        }
    }

    #[test]
    fn the_member_read_of_a_vocab_property_is_its_normalized_iri_text() {
        assert_eq!(
            member(
                smallvec![json!("HTTPS://Example.org/level/high")],
                default_of(NgsiLdAttributeKind::VocabProperty)
            )
            .0,
            Ok(Some(json!("https://example.org/level/high")))
        );
    }
}
