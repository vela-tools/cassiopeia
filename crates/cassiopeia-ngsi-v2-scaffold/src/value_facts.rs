use crate::identifier_shape::NGSI_LD_PREFIX;
use cassiopeia_ngsi_v2::served_member::{ID_MEMBER, TYPE_MEMBER};
use serde_json::Value;
use std::collections::BTreeSet;

/// One thing a value of an attribute, or of a metadata, was seen to be, as far as the rules decide
/// by it. One value gives several facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ValueFact {
    /// Text.
    Text,
    /// A number, a boolean, an array or an object.
    NotText,
    /// Text that starts with `urn:ngsi-ld:`, so names an entity in the NGSI-LD namespace as it is.
    NamespacedId,
    /// One value that is no array and not text in the namespace.
    OtherId,
    /// An array whose every item is text in the namespace.
    NamespacedIds,
    /// An array holding an item that is not text in the namespace.
    OtherIds,
    /// An object or an array holding, at any depth, a key that starts with `@`, or a key `id` or
    /// `type` whose value is not text, which a broker that expands the entity refuses (ETSI GS CIM 009
    /// v1.9.1 clause 4.5.1).
    ExpandedKey,
    /// An array holding such a key and an item that is no object: no attribute type carries it as
    /// served, since a `JsonProperty` carries an object or an array of objects only (clause
    /// 4.5.24.2).
    ExpandedKeyAmidNonObjects,
}

/// Every fact the values of an attribute, or of a metadata, were seen to give.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ValueFacts(BTreeSet<ValueFact>);

impl ValueFacts {
    /// Adds the facts `value` gives.
    pub(crate) fn observe(&mut self, value: &Value) {
        let expanded = holds_expanded_key(value);
        match value {
            Value::String(text) => {
                self.0.extend([ValueFact::Text, id_fact(text)]);
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => {
                self.0.extend([ValueFact::NotText, ValueFact::OtherId]);
            }
            Value::Array(items) => {
                self.0.insert(ValueFact::NotText);
                self.0.insert(if items.iter().all(|item| item.as_str().is_some_and(is_namespaced)) {
                    ValueFact::NamespacedIds
                } else {
                    ValueFact::OtherIds
                });
                if expanded && !items.iter().all(Value::is_object) {
                    self.0.insert(ValueFact::ExpandedKeyAmidNonObjects);
                }
            }
        }
        if expanded {
            self.0.insert(ValueFact::ExpandedKey);
        }
    }

    /// Whether a value gave `fact`.
    #[must_use]
    pub fn seen(&self, fact: ValueFact) -> bool {
        self.0.contains(&fact)
    }

    /// Whether every value was text, and at least one was seen.
    #[must_use]
    pub fn all_text(&self) -> bool {
        self.seen(ValueFact::Text) && !self.seen(ValueFact::NotText)
    }
}

/// Whether `text` starts with the prefix of the NGSI-LD namespace, compared as written, in lowercase
/// (ETSI GS CIM 009 v1.9.1 annex A.3).
pub(crate) fn is_namespaced(text: &str) -> bool {
    text.starts_with(NGSI_LD_PREFIX)
}

/// The fact the single text value `text` gives as an identifier.
fn id_fact(text: &str) -> ValueFact {
    if is_namespaced(text) { ValueFact::NamespacedId } else { ValueFact::OtherId }
}

/// Whether `value` is an object or an array holding, at any depth, a key that starts with `@`, or a
/// key `id` or `type` whose value is not text.
///
/// The core context maps `id` to `@id` and `type` to `@type`, so such a key is a JSON-LD keyword
/// once the entity is expanded, and NGSI-LD admits no embedded `@context` (ETSI GS CIM 009 v1.9.1
/// clause 4.5.1).
fn holds_expanded_key(value: &Value) -> bool {
    match value {
        Value::Object(members) => members
            .iter()
            .any(|(key, member)| key.starts_with('@') || ((key == ID_MEMBER || key == TYPE_MEMBER) && !member.is_string()) || holds_expanded_key(member)),
        Value::Array(items) => items.iter().any(holds_expanded_key),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::value_facts::{ValueFact, ValueFacts};
    use serde_json::{Value, json};
    use std::slice;

    fn facts(values: &[Value]) -> ValueFacts {
        let mut facts = ValueFacts::default();
        for value in values {
            facts.observe(value);
        }
        facts
    }

    #[test]
    fn text_is_told_by_whether_it_is_in_the_namespace() {
        let namespaced = facts(&[json!("urn:ngsi-ld:Device:d-18")]);
        let bare = facts(&[json!("d-17"), json!("URN:NGSI-LD:Device:d-20")]);

        assert!(namespaced.seen(ValueFact::NamespacedId) && !namespaced.seen(ValueFact::OtherId));
        assert!(bare.seen(ValueFact::OtherId) && !bare.seen(ValueFact::NamespacedId));
        assert!(namespaced.all_text() && bare.all_text());
    }

    #[test]
    fn an_array_is_told_by_whether_every_item_is_in_the_namespace() {
        assert!(facts(&[json!(["urn:ngsi-ld:Device:d-18", "urn:ngsi-ld:Device:d-19"])]).seen(ValueFact::NamespacedIds));
        assert!(facts(&[json!(["d-17", "urn:ngsi-ld:Device:d-18"])]).seen(ValueFact::OtherIds));
        assert!(facts(&[json!([5])]).seen(ValueFact::OtherIds));
    }

    #[test]
    fn keys_a_broker_would_expand_are_found_at_any_depth() {
        for value in [
            json!({"type": 3, "on": true}),
            json!({"a": [{"@id": "x"}]}),
            json!([{"id": 5}]),
            json!([1, {"type": 3}]),
        ] {
            assert!(facts(slice::from_ref(&value)).seen(ValueFact::ExpandedKey), "{value}");
        }
        for value in [
            json!({"type": "PostalAddress", "streetAddress": "Gran Vía 1"}),
            json!({"id": "a"}),
            json!("@id"),
            json!(5),
        ] {
            assert!(!facts(slice::from_ref(&value)).seen(ValueFact::ExpandedKey), "{value}");
        }
    }

    #[test]
    fn only_an_array_holding_such_a_key_and_an_item_that_is_no_object_is_left_to_a_person() {
        for value in [json!([1, {"type": 3}]), json!([[{"@id": "x"}]]), json!(["a", {"id": 5}])] {
            assert!(facts(slice::from_ref(&value)).seen(ValueFact::ExpandedKeyAmidNonObjects), "{value}");
        }
        for value in [
            json!({"type": 3}),
            json!([{"id": 5}, {"a": 1}]),
            json!([1, {"type": "PostalAddress"}]),
            json!([1, 2]),
            json!(5),
            json!("a"),
        ] {
            assert!(!facts(slice::from_ref(&value)).seen(ValueFact::ExpandedKeyAmidNonObjects), "{value}");
        }
    }

    #[test]
    fn values_are_all_text_only_when_one_was_seen_and_none_was_anything_else() {
        assert!(!ValueFacts::default().all_text());
        assert!(!facts(&[json!("a"), json!(1)]).all_text());
        assert!(facts(&[json!("a"), json!("b")]).all_text());
    }
}
