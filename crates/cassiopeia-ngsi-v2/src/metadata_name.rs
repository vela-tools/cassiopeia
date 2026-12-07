use derive_more::{Display, From, Into};

/// The name of a metadata of an attribute, as the broker serves it.
///
/// A broker serves an attribute's metadata as a JSON object whose members are its metadata, each
/// named by its key, such as `unitCode` or `TimeInstant`. The name is any text: NGSI-v2 restricts the
/// characters a client may write in one, but a name a broker serves is kept as served, and read back
/// by a mapping as it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Display, From, Into)]
pub struct MetadataName(String);

impl MetadataName {
    /// The name as served.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::metadata_name::MetadataName;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_name_is_kept_as_served() {
        for text in ["unitCode", "TimeInstant", "unit-name", ""] {
            assert_eq!(MetadataName::from(text.to_owned()).as_str(), text);
            assert_eq!(MetadataName::from(text.to_owned()).to_string(), text);
        }
    }

    #[test]
    fn names_are_case_sensitive() {
        assert_ne!(MetadataName::from("timestamp".to_owned()), MetadataName::from("TimeStamp".to_owned()));
    }
}
