use derive_more::{Deref, From};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::sync::Arc;

/// A source record as the fragments expanded from it hold it, from the expander to the entity
/// assembled from it.
///
/// Every fragment of one record shares it, so a record whose entity template has `each` is held
/// once however many entities its items give, while a template reads it whole as `this` beside its
/// item. A clone only bumps a reference count, and a record changed in place is copied first only
/// while another holder still shares it. It is encoded as the record itself, so a store that keeps
/// it on disk keeps one copy per holder.
#[derive(Debug, Clone, PartialEq, Deref, From, Serialize, Deserialize)]
#[deref(forward)]
#[from(forward)]
#[serde(transparent)]
pub struct SharedRecord(Arc<JsonValue>);

impl SharedRecord {
    /// The record `record`, held by nothing else yet.
    #[must_use]
    pub fn new(record: JsonValue) -> SharedRecord {
        SharedRecord(Arc::new(record))
    }

    /// The record, to change in place: copied first when another holder still shares it, so the
    /// change reaches this holder alone.
    #[must_use]
    pub fn make_mut(&mut self) -> &mut JsonValue {
        Arc::make_mut(&mut self.0)
    }

    /// The address of the record held, which identifies it, and every clone of it, for as long as
    /// one of them is alive.
    #[must_use]
    pub fn address(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }
}

#[cfg(test)]
mod tests {
    use crate::shared_record::SharedRecord;
    use pretty_assertions::{assert_eq, assert_ne};
    use serde_json::json;

    #[test]
    fn a_record_reads_as_the_value_it_holds() {
        let record = SharedRecord::new(json!({"stations": [1, 2]}));

        assert_eq!(*record, json!({"stations": [1, 2]}));
        assert_eq!(record["stations"][1], json!(2));
    }

    #[test]
    fn a_clone_shares_the_record_of_its_original() {
        let record = SharedRecord::new(json!({"a": 1}));

        assert_eq!(record.clone().address(), record.address());
        assert_ne!(SharedRecord::new(json!({"a": 1})).address(), record.address());
    }

    #[test]
    fn a_change_to_a_shared_record_reaches_only_the_holder_making_it() {
        let original = SharedRecord::new(json!({"a": 1}));
        let mut changed = original.clone();

        changed.make_mut()["a"] = json!(2);

        assert_eq!(*original, json!({"a": 1}));
        assert_eq!(*changed, json!({"a": 2}));
        assert_ne!(changed.address(), original.address());
    }

    #[test]
    fn a_change_to_a_record_held_once_is_made_in_place() {
        let mut record = SharedRecord::new(json!({"a": 1}));
        let address = record.address();

        record.make_mut()["a"] = json!(2);

        assert_eq!(record.address(), address);
        assert_eq!(*record, json!({"a": 2}));
    }

    #[test]
    fn a_value_converts_into_a_record_holding_it() {
        assert_eq!(SharedRecord::from(json!([1])), SharedRecord::new(json!([1])));
    }

    #[test]
    fn a_record_round_trips_through_its_wire_form_as_the_value_itself() {
        let record = SharedRecord::new(json!({"id": "S1", "n": [1, 2]}));

        let encoded = serde_json::to_string(&record).unwrap();

        assert_eq!(encoded, r#"{"id":"S1","n":[1,2]}"#);
        assert_eq!(serde_json::from_str::<SharedRecord>(&encoded).unwrap(), record);
    }
}
