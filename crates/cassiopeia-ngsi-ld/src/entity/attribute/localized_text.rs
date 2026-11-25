use crate::entity::one_or_more;
use derive_more::From;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use vec1::Vec1;

/// The text of one `languageMap` entry (ETSI GS CIM 009 v1.9.1 Table 5.2.32-1): one string, or
/// several in the same language, in order. One string is written as a string, several as an array.
#[derive(Debug, Clone, PartialEq, Eq, From, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LocalizedText(#[serde(with = "one_or_more")] Vec1<String>);

impl LocalizedText {
    /// The strings, in order.
    #[must_use]
    pub const fn strings(&self) -> &Vec1<String> {
        &self.0
    }
}

// Manual because one string is one entry, which no derive builds into a non-empty list.
impl From<String> for LocalizedText {
    fn from(text: String) -> LocalizedText {
        LocalizedText(Vec1::new(text))
    }
}

// Manual because one string is written bare and several as an array, which no derive expresses.
impl From<LocalizedText> for JsonValue {
    fn from(text: LocalizedText) -> JsonValue {
        let mut strings = text.0.into_vec();
        match strings.len() {
            1 => JsonValue::String(strings.swap_remove(0)),
            _ => JsonValue::Array(strings.into_iter().map(JsonValue::String).collect()),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::attribute::localized_text::LocalizedText;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use vec1::vec1;

    #[test]
    fn one_string_is_the_json_string_and_several_the_json_array() {
        assert_eq!(serde_json::Value::from(LocalizedText::from("a".to_owned())), json!("a"));
        assert_eq!(
            serde_json::Value::from(LocalizedText::from(vec1!["a".to_owned(), "b".to_owned()])),
            json!(["a", "b"])
        );
    }

    #[test]
    fn one_string_is_written_as_a_string_and_several_as_an_array() {
        assert_eq!(serde_json::to_value(LocalizedText::from("a".to_owned())).unwrap(), json!("a"));
        assert_eq!(
            serde_json::to_value(LocalizedText::from(vec1!["a".to_owned(), "b".to_owned()])).unwrap(),
            json!(["a", "b"])
        );
    }
}
