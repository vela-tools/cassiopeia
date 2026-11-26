use cassiopeia_ngsi_ld::{entity::attribute::localized_text::LocalizedText, value::reported_text::is_blank};
use serde_json::Value as JsonValue;
use vec1::Vec1;

/// What one `languageMap` entry's value is (ETSI GS CIM 009 v1.9.1 Table 5.2.32-1), read as the
/// localized text of a mapping format v5 `LanguageProperty`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LocalizedEntry {
    /// A string, or an array of strings, which the entry holds.
    Text(LocalizedText),
    /// Nothing to localize: null, blank text, or an array holding no string that is not blank.
    Absent,
    /// A value of another shape, such as a number or an object, which no entry holds.
    Misshapen,
}

impl LocalizedEntry {
    /// Reads `value` as an entry: a string that is not blank is one string, an array of strings the
    /// strings it holds in order, with every null and blank string left out.
    ///
    /// The entry owns its text, so each string is copied out of the value, which stays with the
    /// caller to be quoted when it is misshapen.
    #[must_use]
    pub(crate) fn of(value: &JsonValue) -> LocalizedEntry {
        match value {
            JsonValue::Null => LocalizedEntry::Absent,
            JsonValue::String(text) if is_blank(text) => LocalizedEntry::Absent,
            JsonValue::String(text) => LocalizedEntry::Text(LocalizedText::from(text.clone())),
            JsonValue::Array(items) => {
                let mut strings = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        JsonValue::Null => {}
                        JsonValue::String(text) if is_blank(text) => {}
                        JsonValue::String(text) => strings.push(text.clone()),
                        JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_) | JsonValue::Object(_) => return LocalizedEntry::Misshapen,
                    }
                }
                Vec1::try_from_vec(strings).map_or(LocalizedEntry::Absent, |strings| LocalizedEntry::Text(LocalizedText::from(strings)))
            }
            JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Object(_) => LocalizedEntry::Misshapen,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute::localized_text::LocalizedEntry;
    use cassiopeia_ngsi_ld::entity::attribute::localized_text::LocalizedText;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use vec1::vec1;

    #[test]
    fn a_string_and_an_array_of_strings_are_localized_text() {
        assert_eq!(
            LocalizedEntry::of(&json!("Hello")),
            LocalizedEntry::Text(LocalizedText::from("Hello".to_owned()))
        );
        assert_eq!(
            LocalizedEntry::of(&json!(["a", null, "", "b"])),
            LocalizedEntry::Text(LocalizedText::from(vec1!["a".to_owned(), "b".to_owned()]))
        );
    }

    #[test]
    fn null_blank_text_and_an_array_of_nothing_are_absent() {
        for value in [json!(null), json!(""), json!("   "), json!([]), json!([null, "", " \t"])] {
            assert_eq!(LocalizedEntry::of(&value), LocalizedEntry::Absent, "{value}");
        }
    }

    #[test]
    fn a_number_an_object_or_an_array_holding_one_is_misshapen() {
        for value in [json!(5), json!(true), json!({"en": "x"}), json!(["a", 1])] {
            assert_eq!(LocalizedEntry::of(&value), LocalizedEntry::Misshapen, "{value}");
        }
    }
}
