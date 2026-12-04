use serde::{
    Deserialize,
    Deserializer,
    Serialize,
    de::{Error, MapAccess, Visitor},
};
use serde_json::{Map, Value};
use std::fmt;

/// One entity of a snapshot, as the broker served it.
///
/// The line is `{"entity": {...}}`, the entity's JSON with its members in the order served, so a line
/// written from an entity as served holds the broker's JSON unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntityLine {
    /// The entity's JSON as the broker served it.
    #[serde(deserialize_with = "distinct_members")]
    entity: Map<String, Value>,
}

/// Reads the entity's members, and refuses one that is named twice: a JSON object that names a
/// member twice reads as its last value, which would lose the other without a trace.
///
/// Only the entity's top level is checked. A broker repeats a key only there: Orion 1.13.0 serves
/// the attribute a user stored and the builtin attribute of the same name both, such as
/// `dateModified`. A key repeated inside an attribute is no broker's output, and reads as its last
/// value.
fn distinct_members<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Map<String, Value>, D::Error> {
    deserializer.deserialize_map(DistinctMembers)
}

/// Reads a JSON object into a map, naming the first member the object holds twice.
struct DistinctMembers;

// Not derivable: serde's derive keeps the last value of a repeated member of a map.
impl<'de> Visitor<'de> for DistinctMembers {
    type Value = Map<String, Value>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Map<String, Value>, A::Error> {
        let mut members = Map::new();
        while let Some((name, value)) = access.next_entry::<String, Value>()? {
            if members.contains_key(&name) {
                return Err(A::Error::custom(format!("the entity names the member `{name}` twice")));
            }
            members.insert(name, value);
        }
        Ok(members)
    }
}

impl EntityLine {
    /// A line for an entity as the broker served it.
    #[must_use]
    pub const fn new(entity: Map<String, Value>) -> EntityLine {
        EntityLine { entity }
    }

    /// The entity's JSON as the broker served it.
    #[must_use]
    pub const fn entity(&self) -> &Map<String, Value> {
        &self.entity
    }

    /// Consumes the line and returns the entity's JSON.
    #[must_use]
    pub fn into_entity(self) -> Map<String, Value> {
        self.entity
    }
}

#[cfg(test)]
mod tests {
    use crate::snapshot::entity_line::EntityLine;
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};

    const SERVED: &str = r#"{"id":"d-17","type":"Device","name":{"type":"Text","value":"Sensor A","metadata":{}}}"#;

    #[test]
    fn an_entity_line_is_the_entity_under_one_member() {
        let entity: Map<String, Value> = serde_json::from_str(SERVED).unwrap();

        assert_eq!(serde_json::to_string(&EntityLine::new(entity)).unwrap(), format!(r#"{{"entity":{SERVED}}}"#));
    }

    #[test]
    fn a_line_with_another_member_or_no_object_is_no_entity_line() {
        for line in [r#"{"thing":{}}"#, r#"{"entity":5}"#, r#"{"entity":{},"x":1}"#, "{}", "[]"] {
            assert!(serde_json::from_str::<EntityLine>(line).is_err(), "{line}");
        }
    }

    #[test]
    fn an_entity_that_names_a_member_twice_is_refused_naming_the_member() {
        let error = serde_json::from_str::<EntityLine>(r#"{"entity":{"id":"a","type":"T","dateModified":1,"dateModified":2}}"#).unwrap_err();

        assert!(error.to_string().contains("the entity names the member `dateModified` twice"), "{error}");
    }

    #[test]
    fn a_member_named_twice_inside_an_attribute_keeps_its_last_value() {
        let line = serde_json::from_str::<EntityLine>(r#"{"entity":{"id":"a","type":"T","x":{"type":"Number","value":1,"value":2}}}"#).unwrap();

        assert_eq!(line.entity().get("x"), Some(&json!({"type": "Number", "value": 2})));
    }
}
