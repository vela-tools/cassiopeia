//! An NGSI-v2 entity a step writes, in its normalized form, and the service path it is written in.

use derive_more::{AsRef, Display};
use serde::Deserialize;
use serde_json::{Map, Value};
use thiserror::Error;

/// An entity as `POST /v2/entities` takes it in its normalized form: `id` and `type` as text, and
/// every other member an attribute.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(try_from = "Map<String, Value>")]
pub(crate) struct NgsiEntity(Map<String, Value>);

impl NgsiEntity {
    /// The entity's id.
    pub(crate) fn id(&self) -> &str {
        self.0.get("id").and_then(Value::as_str).unwrap_or_default()
    }

    /// The entity's type.
    pub(crate) fn entity_type(&self) -> &str {
        self.0.get("type").and_then(Value::as_str).unwrap_or_default()
    }

    /// The entity whole, as the body of a request.
    pub(crate) const fn members(&self) -> &Map<String, Value> {
        &self.0
    }

    /// The entity's attributes, every member but `id` and `type`.
    pub(crate) fn attributes(&self) -> Map<String, Value> {
        self.0
            .iter()
            .filter(|(name, _)| !matches!(name.as_str(), "id" | "type"))
            // The attributes are the body of a request that owns them, while the entity stays whole.
            .map(|(name, attribute)| (name.clone(), attribute.clone()))
            .collect()
    }

    /// The entity in the `keyValues` form: each attribute replaced by its value, so the broker infers
    /// its type and keeps no metadata. `dateExpires` is left out: a broker from Orion 1.15.0 takes it
    /// only as a `DateTime`, and refuses the text the form would make of it.
    pub(crate) fn key_values(&self) -> Map<String, Value> {
        self.0
            .iter()
            .filter(|(name, _)| name.as_str() != "dateExpires")
            // The form is the body of a request that owns it, while the entity stays whole.
            .map(|(name, member)| {
                let value = match name.as_str() {
                    "id" | "type" => member.clone(),
                    _ => member.get("value").cloned().unwrap_or(Value::Null),
                };
                (name.clone(), value)
            })
            .collect()
    }
}

impl TryFrom<Map<String, Value>> for NgsiEntity {
    type Error = NgsiEntityError;

    fn try_from(members: Map<String, Value>) -> Result<NgsiEntity, NgsiEntityError> {
        for member in ["id", "type"] {
            if !members.get(member).is_some_and(Value::is_string) {
                return Err(NgsiEntityError { member });
            }
        }
        Ok(NgsiEntity(members))
    }
}

/// An entity without a text `id` or `type`.
#[derive(Debug, Error)]
#[error("an entity has no text `{member}`")]
pub(crate) struct NgsiEntityError {
    /// The member missing.
    member: &'static str,
}

/// A service path, sent as `Fiware-ServicePath`: `/` or levels each after a `/`.
#[derive(Debug, Display, AsRef, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "String")]
#[as_ref(str)]
pub(crate) struct ServicePath(String);

impl TryFrom<String> for ServicePath {
    type Error = ServicePathError;

    fn try_from(text: String) -> Result<ServicePath, ServicePathError> {
        if text.starts_with('/') {
            Ok(ServicePath(text))
        } else {
            Err(ServicePathError { text })
        }
    }
}

/// A text that is no service path.
#[derive(Debug, Error)]
#[error("`{text}` is no service path, which starts with `/`")]
pub(crate) struct ServicePathError {
    /// The text read.
    text: String,
}

/// An entity and the service path it is written in, `/` when none is named.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct PlacedEntity {
    /// The service path, sent with the entity.
    #[serde(default)]
    pub(crate) service_path: Option<ServicePath>,
    /// The entity.
    pub(crate) entity: NgsiEntity,
}

#[cfg(test)]
mod tests {
    use crate::ngsi_entity::NgsiEntity;
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};

    fn entity(value: Value) -> NgsiEntity {
        let Value::Object(members) = value else { panic!("an object") };
        NgsiEntity::try_from(members).unwrap()
    }

    #[test]
    fn the_key_values_form_keeps_each_attribute_s_value_alone() {
        let entity = entity(json!({
            "id": "d-17",
            "type": "Device",
            "name": { "type": "Text", "value": "Sensor", "metadata": {} },
            "comment": { "type": "None", "value": null },
            "dateExpires": { "type": "DateTime", "value": "2099-01-01T00:00:00.000Z" },
        }));

        assert_eq!(
            Value::Object(entity.key_values()),
            json!({ "id": "d-17", "type": "Device", "name": "Sensor", "comment": null })
        );
        assert_eq!(entity.attributes().keys().collect::<Vec<_>>(), ["name", "comment", "dateExpires"]);
    }

    #[test]
    fn an_entity_without_a_text_id_is_refused() {
        assert!(NgsiEntity::try_from(Map::from_iter([("type".to_owned(), json!("T"))])).is_err());
        assert!(NgsiEntity::try_from(Map::from_iter([("id".to_owned(), json!(1)), ("type".to_owned(), json!("T"))])).is_err());
    }
}
