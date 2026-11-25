use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as DeError};
use vec1::Vec1;

/// Writes `items` as NGSI-LD writes a member whose table admits one value or an array of them, such
/// as an entity's `type` (ETSI GS CIM 009 v1.9.1 clause 4.5.1), a Relationship's `object` and
/// `objectType` (Table 5.2.6-1) or a `VocabProperty`'s `vocab` (Table 5.2.35-1): the one item bare,
/// several as an array in order.
pub(crate) struct OneOrMore<'a, T>(pub(crate) &'a Vec1<T>);

// No derive writes a non-empty list bare when it holds one item.
impl<T: Serialize> Serialize for OneOrMore<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0.as_slice() {
            [one] => one.serialize(serializer),
            several => serializer.collect_seq(several),
        }
    }
}

/// Serializes `items` as [`OneOrMore`] writes them, for a field declared with `#[serde(with)]`.
///
/// # Errors
/// Returns the serializer's error if an item cannot be serialized.
pub(crate) fn serialize<T: Serialize, S: Serializer>(items: &Vec1<T>, serializer: S) -> Result<S::Ok, S::Error> {
    OneOrMore(items).serialize(serializer)
}

/// Reads one item, or a non-empty array of them, as [`OneOrMore`] writes them, for a field declared
/// with `#[serde(with)]`.
///
/// # Errors
/// Returns the deserializer's error for anything else, an empty array included.
pub(crate) fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(deserializer: D) -> Result<Vec1<T>, D::Error> {
    /// The two shapes the member is written in.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Shape<T> {
        One(T),
        Several(Vec<T>),
    }

    match Shape::deserialize(deserializer)? {
        Shape::One(item) => Ok(Vec1::new(item)),
        Shape::Several(items) => Vec1::try_from_vec(items).map_err(|_| DeError::custom("an empty array holds no value")),
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::one_or_more::{OneOrMore, deserialize};
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use vec1::{Vec1, vec1};

    fn read(json: JsonValue) -> Result<Vec1<String>, serde_json::Error> {
        deserialize(json)
    }

    #[test]
    fn one_item_is_written_bare_and_several_as_an_array_in_order() {
        assert_eq!(serde_json::to_value(OneOrMore(&vec1!["a".to_owned()])).unwrap(), json!("a"));
        assert_eq!(
            serde_json::to_value(OneOrMore(&vec1!["b".to_owned(), "a".to_owned()])).unwrap(),
            json!(["b", "a"])
        );
    }

    #[test]
    fn one_item_or_an_array_of_them_is_read_back() {
        assert_eq!(read(json!("a")).unwrap(), vec1!["a".to_owned()]);
        assert_eq!(read(json!(["a", "b"])).unwrap(), vec1!["a".to_owned(), "b".to_owned()]);
    }

    #[test]
    fn an_empty_array_holds_no_value() {
        assert!(read(json!([])).is_err());
    }
}
