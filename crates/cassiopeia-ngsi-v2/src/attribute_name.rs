use derive_more::{Display, From, Into};
use serde::Deserialize;

/// The name of a member of an entity, as the broker serves it.
///
/// A broker serves an entity as a JSON object whose members other than `id` and `type` are its
/// attributes, each named by its key. The name is any text: NGSI-v2 restricts the characters a
/// client may write in one, but a name a broker serves is kept as served, and read back by a mapping
/// as it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Display, From, Into, Deserialize)]
pub struct AttributeName(String);

impl AttributeName {
    /// The name as served.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute_name::AttributeName;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_name_is_kept_as_served() {
        for text in ["NO2", "temperature-max", "Camera Área", "", "dateModified"] {
            assert_eq!(AttributeName::from(text.to_owned()).as_str(), text);
        }
    }

    #[test]
    fn a_name_displays_as_its_text() {
        assert_eq!(AttributeName::from("battery level".to_owned()).to_string(), "battery level");
    }

    #[test]
    fn a_name_is_the_text_it_was_made_from() {
        let name = AttributeName::from("NO2".to_owned());

        assert_eq!(String::from(name.clone()), "NO2");
        assert_eq!(name, AttributeName::from("NO2".to_owned()));
        assert!(name != AttributeName::from("no2".to_owned()), "names are case-sensitive");
    }
}
