use crate::{
    duplicate_dataset_ids::DuplicateDatasetIds,
    entity_losses::EntityLosses,
    unknown_unit_codes::UnknownUnitCodes,
    unusable_dataset_ids::UnusableDatasetIds,
};
use cassiopeia_ir::entity_site::EntitySite;
use cassiopeia_unreadable_timestamps::unreadable_timestamps::UnreadableTimestamps;

/// The qualifiers one batch's transformation could not use, one sink per reason.
///
/// Each reason is a different problem with a different fix, so each keeps its own sink and is
/// reported under its own code; they travel together because every one of them is a qualifier the
/// mapping declared and the record could not supply, met in the same stage, over the same batch. An
/// unreadable timestamp or an unknown unit code leaves its attribute without the qualifier; an
/// unusable `datasetId` drops the instance, or the attribute, that carries it.
#[derive(Default)]
pub struct QualifierLosses {
    /// `observedAt` and `expiresAt` texts that read as no instant (ETSI GS CIM 009 v1.9.1 clauses
    /// 4.5.2.2 and 4.22).
    pub timestamps: UnreadableTimestamps,
    /// `unitCode` texts that are no UN/CEFACT Recommendation No. 20 code (clause 4.5.2).
    pub unit_codes: UnknownUnitCodes,
    /// `datasetId` texts that are neither a URI nor `@none` (clause 4.5.5.1).
    pub dataset_ids: UnusableDatasetIds,
    /// Instances dropped because an earlier instance of their attribute resolved to the same
    /// `datasetId`, or both to the default instance (clause 4.5.5).
    pub duplicate_dataset_ids: DuplicateDatasetIds,
}

impl QualifierLosses {
    /// Opens a set of empty sinks.
    #[must_use]
    pub fn new() -> QualifierLosses {
        QualifierLosses::default()
    }

    /// These losses, as met by the attributes of the entity at `site`, if any.
    #[must_use]
    pub const fn of_entity<'a>(&'a self, site: Option<&'a EntitySite>) -> EntityLosses<'a> {
        EntityLosses { sinks: self, site }
    }
}

#[cfg(test)]
mod tests {
    use crate::qualifier_losses::QualifierLosses;

    #[test]
    fn a_fresh_set_of_sinks_holds_nothing() {
        let losses = QualifierLosses::new();

        assert!(losses.timestamps.is_empty());
        assert!(losses.unit_codes.is_empty());
        assert!(losses.dataset_ids.is_empty());
        assert!(losses.duplicate_dataset_ids.is_empty());
    }
}
