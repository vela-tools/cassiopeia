use serde::{
    Deserialize,
    Deserializer,
    de::{Error, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Number, Value as JsonValue};
use std::fmt::{Formatter, Result as FmtResult};

/// A JSON value read so that an object declaring one key twice is refused, at any depth.
///
/// A JSON5 object that repeats a key is read by every JSON parser as holding the last value alone,
/// so a mapping that declares an entity label, an attribute or a member twice would lose the first
/// declaration without a word. Reading the document through this type refuses it instead, naming the
/// key.
pub(crate) struct UniqueKeys(pub(crate) JsonValue);

// Manual because the refusal of a repeated key is the point, and no derive reads an arbitrary JSON
// value with a check on its objects.
impl<'de> Deserialize<'de> for UniqueKeys {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<UniqueKeys, D::Error> {
        deserializer.deserialize_any(UniqueKeysVisitor).map(UniqueKeys)
    }
}

/// Builds a [`JsonValue`] from whatever the document holds, refusing an object that repeats a key.
struct UniqueKeysVisitor;

// Manual for the reason `UniqueKeys`'s `Deserialize` is.
impl<'de> Visitor<'de> for UniqueKeysVisitor {
    type Value = JsonValue;

    fn expecting(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E: Error>(self, value: bool) -> Result<JsonValue, E> {
        Ok(JsonValue::Bool(value))
    }

    fn visit_i64<E: Error>(self, value: i64) -> Result<JsonValue, E> {
        Ok(JsonValue::Number(value.into()))
    }

    fn visit_u64<E: Error>(self, value: u64) -> Result<JsonValue, E> {
        Ok(JsonValue::Number(value.into()))
    }

    fn visit_f64<E: Error>(self, value: f64) -> Result<JsonValue, E> {
        Number::from_f64(value)
            .map(JsonValue::Number)
            .ok_or_else(|| E::custom(format!("`{value}` is no JSON number")))
    }

    fn visit_str<E: Error>(self, value: &str) -> Result<JsonValue, E> {
        Ok(JsonValue::String(value.to_owned()))
    }

    fn visit_string<E: Error>(self, value: String) -> Result<JsonValue, E> {
        Ok(JsonValue::String(value))
    }

    fn visit_unit<E: Error>(self) -> Result<JsonValue, E> {
        Ok(JsonValue::Null)
    }

    fn visit_none<E: Error>(self) -> Result<JsonValue, E> {
        Ok(JsonValue::Null)
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<JsonValue, D::Error> {
        UniqueKeys::deserialize(deserializer).map(|value| value.0)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<JsonValue, A::Error> {
        let mut items = Vec::with_capacity(sequence.size_hint().unwrap_or_default());
        while let Some(UniqueKeys(item)) = sequence.next_element()? {
            items.push(item);
        }
        Ok(JsonValue::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut members: A) -> Result<JsonValue, A::Error> {
        let mut object = Map::new();
        while let Some(key) = members.next_key::<String>()? {
            if object.contains_key(&key) {
                return Err(Error::custom(format!(
                    "the key `{key}` is declared twice in one object, and only one of the two can be read"
                )));
            }
            let UniqueKeys(value) = members.next_value()?;
            object.insert(key, value);
        }
        Ok(JsonValue::Object(object))
    }
}

#[cfg(test)]
mod tests {
    use crate::unique_keys::UniqueKeys;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn read(content: &str) -> Result<serde_json::Value, String> {
        serde_json5::from_str::<UniqueKeys>(content)
            .map(|value| value.0)
            .map_err(|error| error.to_string())
    }

    #[test]
    fn a_document_is_read_as_the_json_it_holds_keeping_the_order_of_its_keys() {
        assert_eq!(
            read(r#"{ b: 1, a: [true, null, 2.5, "x"], c: { d: -3 } }"#).unwrap(),
            json!({ "b": 1, "a": [true, null, 2.5, "x"], "c": { "d": -3 } })
        );
        assert_eq!(read(r"{ b: 1, a: 2 }").unwrap().as_object().unwrap().keys().collect::<Vec<_>>(), ["b", "a"]);
    }

    #[test]
    fn an_object_declaring_a_key_twice_is_refused_naming_it_at_any_depth() {
        for content in [r"{ s: 1, s: 2 }", r"{ entities: { s: { t: 1, t: 2 } } }", r"[{ a: 1 }, { a: 1, a: 1 }]"] {
            let error = read(content).unwrap_err();
            assert!(error.contains("is declared twice in one object"), "{content}: {error}");
        }
    }
}
