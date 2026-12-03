use crate::template::printed_text::printed_text;
use cassiopeia_ngsi_ld::{entity::attribute::language_key::LanguageKey, value::reported_text::is_blank};
use derive_more::Display;
use serde_json::Value as JsonValue;
use std::borrow::Cow;

/// A language as a mapping or a record writes it, the key `language_map` writes a text under.
///
/// It is not checked to be a language tag: the reader of a `languageMap` keeps an entry keyed by an
/// RFC 5646 tag or `@none` and leaves out any other (ETSI GS CIM 009 v1.9.1 clause 4.5.18.2), so
/// the filter and the object form of a `languageMap` can never disagree about which keys are tags.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display)]
#[display("{_0}")]
pub struct WrittenLanguage<'a>(Cow<'a, str>);

impl<'a> WrittenLanguage<'a> {
    /// The language `text` names, or `None` when it is blank and names none.
    #[must_use]
    pub fn named(text: impl Into<Cow<'a, str>>) -> Option<WrittenLanguage<'a>> {
        let text = text.into();
        (!is_blank(&text)).then_some(WrittenLanguage(text))
    }

    /// `@none`, the key of a text in no language (ETSI GS CIM 009 v1.9.1 clause 4.5.18.2). A
    /// language written as `@none` is this language, so its texts join those that name none.
    #[must_use]
    pub fn none() -> WrittenLanguage<'a> {
        WrittenLanguage(Cow::Owned(LanguageKey::None.to_string()))
    }

    /// The language `value` names: text as it is written, and any other value as its printed text,
    /// which names no tag the reader of a `languageMap` keeps. Null and blank text name none.
    #[must_use]
    pub fn of(value: &'a JsonValue) -> Option<WrittenLanguage<'a>> {
        match value {
            JsonValue::Null => None,
            JsonValue::String(text) => WrittenLanguage::named(text.as_str()),
            other @ (JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_) | JsonValue::Object(_)) => WrittenLanguage::named(printed_text(other)),
        }
    }

    /// The language, borrowed from this one.
    #[must_use]
    pub fn borrowed(&self) -> WrittenLanguage<'_> {
        WrittenLanguage(Cow::Borrowed(&self.0))
    }

    /// The language, owning its text.
    #[must_use]
    pub fn into_owned(self) -> WrittenLanguage<'static> {
        WrittenLanguage(Cow::Owned(self.0.into_owned()))
    }

    /// The language as text, the key of the entry it names.
    #[must_use]
    pub fn into_key(self) -> String {
        self.0.into_owned()
    }

    /// The language as it is written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::template::filter::written_language::WrittenLanguage;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn text_names_the_language_it_is_written_as() {
        assert_eq!(WrittenLanguage::named("sl").map(WrittenLanguage::into_key).as_deref(), Some("sl"));
        assert_eq!(WrittenLanguage::named(" en-GB ").map(WrittenLanguage::into_key).as_deref(), Some(" en-GB "));
        assert_eq!(WrittenLanguage::named("not a tag").map(WrittenLanguage::into_key).as_deref(), Some("not a tag"));
    }

    #[test]
    fn blank_text_names_no_language() {
        assert_eq!(WrittenLanguage::named(""), None);
        assert_eq!(WrittenLanguage::named("  "), None);
    }

    #[test]
    fn a_value_names_its_text_and_null_names_none() {
        let named = |value| WrittenLanguage::of(&value).map(WrittenLanguage::into_key);

        assert_eq!(named(json!("en")).as_deref(), Some("en"));
        assert_eq!(named(json!(7)).as_deref(), Some("7"));
        assert_eq!(named(json!(true)).as_deref(), Some("true"));
        assert_eq!(named(json!(null)), None);
        assert_eq!(named(json!(" ")), None);
    }

    #[test]
    fn none_is_the_language_written_as_none() {
        assert_eq!(WrittenLanguage::none().into_key(), "@none");
        assert_eq!(WrittenLanguage::named("@none"), Some(WrittenLanguage::none()));
    }

    #[test]
    fn a_language_borrowed_or_owned_is_the_same_language() {
        let language = WrittenLanguage::named("de").unwrap();

        assert_eq!(language.borrowed(), language);
        assert_eq!(language.borrowed().into_owned(), language);
        assert_eq!(language.to_string(), "de");
        assert_eq!(language.as_str(), "de");
    }
}
