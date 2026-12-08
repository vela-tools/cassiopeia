//! Entities generated from a template, numbered from 1 or from the number a step names.
//!
//! A template is one entity whose texts may hold the entity's number: `{n}`, `{n:04}` for the number
//! zero-padded to four digits, or `{n%120}` for its remainder by 120. A text that is `{n}` or `{n%120}`
//! and nothing else becomes the number itself, so `"value": "{n%120}"` writes a JSON number, while
//! `"id": "v-{n:04}"` writes the text `v-0001`, and `{n:04}` alone the text `0001`. Two more tokens
//! make large values without writing them out: `{text:900000}` is that many characters `x`, and a text
//! that is `{list:2000}` and nothing else becomes the array of the numbers 1 to 2000.

use crate::ngsi_entity::{NgsiEntity, NgsiEntityError, PlacedEntity, ServicePath};
use lazy_regex::{Captures, regex};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::num::NonZeroUsize;

/// What a generated dataset holds: its template, the size of each batch it is written in, and the
/// service path of every entity.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Generator {
    /// The entity every generated entity is made from.
    template: Map<String, Value>,
    /// How many entities one `POST /v2/op/update` writes.
    batch_size: NonZeroUsize,
    /// The service path every entity is written in, `/` when none is named.
    #[serde(default)]
    service_path: Option<ServicePath>,
}

impl Generator {
    /// How many entities one request writes.
    pub(crate) const fn batch_size(&self) -> NonZeroUsize {
        self.batch_size
    }

    /// The `count` entities numbered from `first`.
    pub(crate) fn entities(&self, first: u32, count: u32) -> Result<Vec<PlacedEntity>, NgsiEntityError> {
        (first..first.saturating_add(count))
            .map(|number| {
                NgsiEntity::try_from(numbered_members(&self.template, number)).map(|entity| PlacedEntity {
                    // Each generated entity owns its path, as an entity read from a list does.
                    service_path: self.service_path.clone(),
                    entity,
                })
            })
            .collect()
    }
}

/// `members` with every token of the entity's number replaced.
fn numbered_members(members: &Map<String, Value>, number: u32) -> Map<String, Value> {
    // Every generated entity owns its members, built anew from the one template.
    members.iter().map(|(name, member)| (name.clone(), numbered(member, number))).collect()
}

/// `value` with every token of the entity's number replaced.
fn numbered(value: &Value, number: u32) -> Value {
    match value {
        Value::String(text) => numbered_text(text, number),
        Value::Array(items) => Value::Array(items.iter().map(|item| numbered(item, number)).collect()),
        Value::Object(members) => Value::Object(numbered_members(members, number)),
        // A value with no text to number is copied into the entity as it is.
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
    }
}

/// A text with its tokens replaced, or the number or the list itself when the text is one such token
/// alone.
fn numbered_text(text: &str, number: u32) -> Value {
    if let Some(captures) = regex!(r"^\{list:(\d+)\}$").captures(text) {
        return Value::Array((1..=count_of(&captures)).map(Value::from).collect());
    }
    let token = regex!(r"\{n(?::0(\d+)|%(\d+))?\}");
    if let Some(found) = token.find(text)
        && found.start() == 0
        && found.end() == text.len()
        && let Some(captures) = token.captures(text)
        && captures.get(1).is_none()
    {
        return Value::from(value_of(&captures, number));
    }
    let numbered = token.replace_all(text, |captures: &Captures| match captures.get(1) {
        Some(width) => format!("{number:0width$}", width = width.as_str().parse().unwrap_or(0)),
        None => value_of(captures, number).to_string(),
    });
    Value::String(
        regex!(r"\{text:(\d+)\}")
            .replace_all(&numbered, |captures: &Captures| "x".repeat(count_of(captures)))
            .into_owned(),
    )
}

/// The count a `{text:N}` or `{list:N}` token names.
fn count_of(captures: &Captures) -> usize {
    captures.get(1).and_then(|count| count.as_str().parse().ok()).unwrap_or(0)
}

/// The number a token stands for: the entity's number, or its remainder by the token's divisor.
fn value_of(captures: &Captures, number: u32) -> u32 {
    match captures.get(2).and_then(|divisor| divisor.as_str().parse::<u32>().ok()) {
        Some(divisor) if divisor > 0 => number % divisor,
        Some(_) | None => number,
    }
}

#[cfg(test)]
mod tests {
    use crate::generator::Generator;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    #[test]
    fn each_entity_gets_its_number_padded_or_divided_as_its_template_asks() {
        let generator: Generator = serde_json5::from_str(
            r#"{
                template: {
                    id: "v-{n:04}",
                    type: "Vehicle",
                    speed: { type: "Number", value: "{n%120}" },
                    refDevice: { type: "Relationship", value: "d-{n%10}" },
                    rank: { type: "Number", value: "{n}" },
                },
                batchSize: 100,
            }"#,
        )
        .unwrap();

        let entities = generator.entities(1, 121).unwrap();

        assert_eq!(entities.len(), 121);
        assert_eq!(
            Value::Object(entities[120].entity.members().clone()),
            json!({
                "id": "v-0121",
                "type": "Vehicle",
                "speed": { "type": "Number", "value": 1 },
                "refDevice": { "type": "Relationship", "value": "d-1" },
                "rank": { "type": "Number", "value": 121 },
            })
        );
    }

    #[test]
    fn a_step_numbers_from_its_first_and_large_values_are_made_from_their_tokens() {
        let generator: Generator = serde_json5::from_str(
            r#"{ template: { id: "v-{n:04}", type: "Vehicle", blob: { type: "Text", value: "a{text:3}" }, items: { type: "StructuredValue", value: "{list:3}" } }, batchSize: 8 }"#,
        )
        .unwrap();

        let entities = generator.entities(101, 2).unwrap();

        assert_eq!(entities.iter().map(|placed| placed.entity.id()).collect::<Vec<_>>(), ["v-0101", "v-0102"]);
        assert_eq!(
            Value::Object(entities[0].entity.members().clone()),
            json!({
                "id": "v-0101",
                "type": "Vehicle",
                "blob": { "type": "Text", "value": "axxx" },
                "items": { "type": "StructuredValue", "value": [1, 2, 3] },
            })
        );
    }
}
