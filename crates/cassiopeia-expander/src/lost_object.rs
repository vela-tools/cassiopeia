use cassiopeia_batch_sink::recurring::Recurring;
use cassiopeia_ir::{relationship_path::RelationshipPath, sited::Sited};
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
use std::num::NonZeroU64;

/// Why one object of a relationship was left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectLoss {
    /// The object rendered as no absolute URI, or as a `urn:` URI that is no URN (ETSI GS CIM 009
    /// v1.9.1 Tables 5.2.6-1 and 5.2.37-1).
    NotAUri,
    /// A value that is no text was inserted into the object's template.
    NotText,
}

/// The relationship, and the reason, one sink entry gathers the objects it left out under.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LostObjectKey {
    /// The relationship, by its path from the entity, with the entity of a mapping format v5 document
    /// it is declared in.
    pub relationship: Sited<RelationshipPath>,
    /// Why its objects were left out.
    pub loss: ObjectLoss,
}

/// The objects one relationship left out for one reason over one batch: the first entity and what
/// its object rendered as, and how many objects were left out.
#[derive(Debug)]
pub struct LostObject {
    /// The first entity whose object was left out.
    pub entity: NgsiLdUri,
    /// What the first object rendered as, the URI text that is no URI, or the shape of the value
    /// that is no text.
    pub example: Box<str>,
    /// How many objects were left out.
    pub occurrences: NonZeroU64,
}

impl LostObject {
    /// Opens a record holding `entity` and `example` as its first loss.
    #[must_use]
    pub fn first(entity: &NgsiLdUri, example: &str) -> LostObject {
        LostObject {
            // The record outlives the entity whose identifier it keeps; this runs once per
            // relationship and batch, on the failure path only.
            entity: entity.clone(),
            example: Box::from(example),
            occurrences: NonZeroU64::MIN,
        }
    }
}

impl Recurring for LostObject {
    fn count_more(&mut self, occurrences: NonZeroU64) {
        self.occurrences = self.occurrences.saturating_add(occurrences.get());
    }

    fn occurrences(&self) -> NonZeroU64 {
        self.occurrences
    }
}

#[cfg(test)]
mod tests {
    use crate::lost_object::LostObject;
    use cassiopeia_batch_sink::recurring::Recurring;
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
    use pretty_assertions::assert_eq;
    use std::num::NonZeroU64;

    #[test]
    fn a_record_opens_with_its_first_entity_and_object_and_counts_every_later_loss() {
        let entity = "urn:ngsi-ld:T:1".parse::<NgsiLdUri>().unwrap();
        let mut lost = LostObject::first(&entity, "B 12");
        lost.count_more(NonZeroU64::new(2).unwrap());

        assert_eq!(lost.occurrences().get(), 3);
        assert_eq!((lost.entity, lost.example.as_ref()), (entity, "B 12"));
    }
}
