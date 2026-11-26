use crate::lost_object::{LostObject, LostObjectKey, ObjectLoss};
use cassiopeia_batch_sink::batch_sink::BatchSink;
use cassiopeia_ir::{relationship_path::RelationshipPath, sited::Sited};
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
use derive_more::{Deref, Into};

/// The relationship objects one batch left out because they rendered as no URI, or a value that is
/// no text was inserted into them, one record per relationship of each entity and reason.
///
/// An object left out costs only itself: the relationship keeps the objects that did render, and an
/// entity whose relationship is left with none is written without it.
#[derive(Default, Deref, Into)]
pub struct LostObjects(BatchSink<LostObjectKey, LostObject>);

impl LostObjects {
    /// Opens an empty sink.
    #[must_use]
    pub fn new() -> LostObjects {
        LostObjects::default()
    }

    /// Records that `entity` left out an object of `relationship` for `loss`, the object having
    /// rendered as `example`.
    pub fn record(&self, relationship: &Sited<RelationshipPath>, loss: ObjectLoss, entity: &NgsiLdUri, example: &str) {
        let key = LostObjectKey {
            // The key is built to look the record up, and kept only when the record is new.
            relationship: relationship.clone(),
            loss,
        };
        self.0.tally(&key, || (key.clone(), LostObject::first(entity, example)));
    }
}

#[cfg(test)]
mod tests {
    use crate::{lost_object::ObjectLoss, lost_objects::LostObjects};
    use cassiopeia_batch_sink::{batch_sink::BatchSink, recurring::Recurring};
    use cassiopeia_ir::{relationship_path::RelationshipPath, sited::Sited};
    use cassiopeia_ngsi_ld::entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use pretty_assertions::assert_eq;

    #[test]
    fn every_object_one_relationship_leaves_out_for_one_reason_is_counted_against_one_record() {
        let sink = LostObjects::new();
        let owner = Sited::new(None, RelationshipPath::flat(NameBuf::new("owner").unwrap()));
        let first = "urn:ngsi-ld:T:1".parse::<NgsiLdUri>().unwrap();
        sink.record(&owner, ObjectLoss::NotAUri, &first, "B 12");
        sink.record(&owner, ObjectLoss::NotAUri, &"urn:ngsi-ld:T:2".parse::<NgsiLdUri>().unwrap(), "C 3");
        sink.record(&owner, ObjectLoss::NotText, &first, "a boolean");

        let entries = BatchSink::from(sink).into_entries().collect::<Vec<_>>();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0.loss, ObjectLoss::NotAUri);
        assert_eq!(entries[0].1.entity, first);
        assert_eq!(entries[0].1.example.as_ref(), "B 12");
        assert_eq!(entries[0].1.occurrences().get(), 2);
        assert_eq!(entries[1].0.loss, ObjectLoss::NotText);
    }
}
