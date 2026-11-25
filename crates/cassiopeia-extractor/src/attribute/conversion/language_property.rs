use crate::attribute::{
    conversion::{attribute_conversion::AttributeConversion, json_text, part_merge::PartMerge, source_parts::SourceParts, value_reading},
    localized_text::LocalizedEntry,
};
use cassiopeia_ir::attribute_content::AttributeContent;
use cassiopeia_mapping::{
    document::language_map_reading::LanguageMapReading,
    reading::{read_context::ReadContext, required_value::RequiredValue, value_refusal::ValueRefusal},
};
use cassiopeia_ngsi_ld::{
    entity::attribute::{language_key::LanguageKey, language_property::LanguageMap, localized_text::LocalizedText},
    value::{json_payload::JsonObject, omitted_nulls::OmittedNulls, types::Value},
};
use langtag::LangTagBuf;
use serde_json::Value as JsonValue;

/// The conversion of a `LanguageProperty` read from one source into its `languageMap` (ETSI GS CIM
/// 009 v1.9.1 clause 4.5.18), reading its entries as the reading says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LanguageMapConversion(pub(crate) LanguageMapReading);

/// The conversion of one `languageMap` entry into the localized string it holds (ETSI GS CIM 009
/// v1.9.1 clause 4.5.18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LanguageTextConversion;

/// Reads one object of text keyed by language, or its JSON text, as the `languageMap`.
///
/// Under the localized reading an entry keyed by a well-formed BCP-47 tag or `@none` and holding a
/// string or an array of strings enters the map; under the mapping format v4 reading only an entry
/// keyed by a tag and holding one string does. Any other entry, a null one included, is no localized
/// text and is left out. Blank text and a null value are
/// values the record does not carry and yield no map. A value that is no object, or an object with
/// no entry that can enter the map, is refused as not [`RequiredValue::LanguageMap`]: an empty
/// `languageMap` carries no value at all. Reading builds the map the type holds, so admitting keeps
/// it as it is.
impl AttributeConversion for LanguageMapConversion {
    type Content = LanguageMap;
    type Reading = LanguageMap;

    fn read(self, parts: SourceParts, _ctx: &mut ReadContext<'_>) -> Result<Option<LanguageMap>, ValueRefusal> {
        PartMerge::Text
            .merge(parts)
            .map_or(Ok(None), |value| json_text::read_object(value, RequiredValue::LanguageMap))?
            .map(|entries| language_map(entries, self.0))
            .transpose()
    }

    fn admit(self, reading: LanguageMap, _omitted: &mut OmittedNulls) -> Result<Option<LanguageMap>, ValueRefusal> {
        Ok(Some(reading))
    }

    fn into_json(reading: LanguageMap) -> JsonValue {
        JsonValue::from(AttributeContent::Language(reading))
    }
}

/// Reads an entry's value as text: text as it is, and any other value as its compact JSON text (see
/// [`value_reading::read_text`]). Reading never refuses an entry, and admitting keeps the text as it
/// is.
impl AttributeConversion for LanguageTextConversion {
    type Content = Value;
    type Reading = Value;

    fn read(self, parts: SourceParts, ctx: &mut ReadContext<'_>) -> Result<Option<Value>, ValueRefusal> {
        Ok(value_reading::read_text(parts, ctx.omitted))
    }

    fn admit(self, reading: Value, _omitted: &mut OmittedNulls) -> Result<Option<Value>, ValueRefusal> {
        Ok(Some(reading))
    }

    fn into_json(reading: Value) -> JsonValue {
        JsonValue::from(reading)
    }
}

/// The entries of an object that can enter a `languageMap`.
///
/// # Errors
/// Returns [`ValueRefusal::UnusableValue`] quoting the object as its compact JSON text when no
/// entry can.
fn language_map(entries: JsonObject, reading: LanguageMapReading) -> Result<LanguageMap, ValueRefusal> {
    let map = entries
        .iter()
        .filter_map(|(language, text)| match reading {
            LanguageMapReading::Localized => match LocalizedEntry::of(text) {
                LocalizedEntry::Text(text) => Some((LanguageKey::new(language).ok()?, text)),
                LocalizedEntry::Absent | LocalizedEntry::Misshapen => None,
            },
            LanguageMapReading::V4 => Some((
                LanguageKey::Tag(LangTagBuf::new(language.clone()).ok()?),
                LocalizedText::from(text.as_str()?.to_owned()),
            )),
        })
        .collect::<LanguageMap>();

    if map.is_empty() {
        Err(ValueRefusal::unusable(RequiredValue::LanguageMap, &JsonValue::Object(entries).to_string()))
    } else {
        Ok(map)
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute::conversion::fixtures::{apply, converted, declared, default_of, language_entry};
    use cassiopeia_ir::attribute_content::AttributeContent;
    use cassiopeia_mapping::{
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        transformation::Transformation,
    };
    use cassiopeia_ngsi_ld::{
        entity::attribute::{NgsiLdAttributeKind, language_key::LanguageKey, language_property::LanguageMap, localized_text::LocalizedText},
        value::types::Value,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use smallvec::smallvec;

    fn language(part: JsonValue) -> Result<Option<AttributeContent>, ValueRefusal> {
        apply(smallvec![part], default_of(NgsiLdAttributeKind::LanguageProperty), None)
    }

    fn language_map(entries: &[(&str, &str)]) -> LanguageMap {
        entries
            .iter()
            .map(|(tag, text)| (LanguageKey::new(tag).unwrap(), LocalizedText::from((*text).to_owned())))
            .collect()
    }

    #[test]
    fn an_object_of_tagged_text_under_the_object_transformation_becomes_its_language_map() {
        assert_eq!(
            apply(
                smallvec![json!({"fr": "Musée", "nl": "Museum"})],
                declared(NgsiLdAttributeKind::LanguageProperty, Transformation::Object),
                None
            ),
            Ok(Some(AttributeContent::Language(language_map(&[("fr", "Musée"), ("nl", "Museum")]))))
        );
    }

    #[test]
    fn an_object_of_tagged_text_becomes_a_language_map_keeping_only_its_usable_entries() {
        assert_eq!(
            language(json!({"en": "hello", "pt-BR": "olá", "not a tag!": "x", "fr": 7, "de": null})),
            Ok(Some(AttributeContent::Language(language_map(&[("en", "hello"), ("pt-BR", "olá")]))))
        );
    }

    #[test]
    fn the_json_text_of_a_map_becomes_the_language_map() {
        assert_eq!(
            language(json!(r#"{"en":"Hello"}"#)),
            Ok(Some(AttributeContent::Language(language_map(&[("en", "Hello")]))))
        );
    }

    #[test]
    fn plain_text_is_no_language_map_and_is_refused_quoting_the_text() {
        assert_eq!(
            language(json!("plain text")),
            Err(ValueRefusal::unusable(RequiredValue::LanguageMap, "plain text"))
        );
    }

    #[test]
    fn an_object_with_no_tagged_text_is_refused_quoting_its_rendering() {
        assert_eq!(
            language(json!({"not a tag!": "hello", "en": 7})),
            Err(ValueRefusal::unusable(RequiredValue::LanguageMap, r#"{"not a tag!":"hello","en":7}"#))
        );
    }

    #[test]
    fn a_blank_language_source_is_absent_rather_than_refused() {
        for part in [json!(""), json!("   "), JsonValue::Null] {
            assert_eq!(language(part), Ok(None));
        }
    }

    #[test]
    fn a_language_map_entry_reads_its_value_as_text() {
        let entry = language_entry();

        assert_eq!(converted(smallvec![json!(12)], entry, None), Some(Value::String("12".into())));
    }
}
