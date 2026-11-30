use crate::{
    discarded_observations::DiscardedObservations,
    merged_records::MergedRecords,
    types_joins::TypesJoins,
    unreadable_observations::UnreadableObservations,
};

/// What an assembly scan found lost or joined, one tally per reason.
///
/// Each reason is a different problem with a different fix, so each keeps its own tally and is
/// reported under its own code; they travel together because all are read off the same stored
/// fragments, in the same scan, while the store hands them over for the one and only time.
#[derive(Debug, Default)]
pub struct AssemblyLosses {
    /// Records of one mapping that resolved to one id and disagreed on a field.
    pub merged: MergedRecords,
    /// Records a current-state store discarded because their `observedAt` template failed.
    pub discarded: DiscardedObservations,
    /// Records a current-state store discarded because their `observedAt` text reads as no instant.
    pub unreadable: UnreadableObservations,
    /// Ids entity templates of different typings gave, which are written as entities of every type
    /// they declare.
    pub joined: TypesJoins,
}

impl AssemblyLosses {
    /// Opens a set of empty tallies.
    #[must_use]
    pub fn new() -> AssemblyLosses {
        AssemblyLosses::default()
    }
}

#[cfg(test)]
mod tests {
    use crate::assembly_losses::AssemblyLosses;

    #[test]
    fn a_fresh_set_of_tallies_holds_nothing() {
        let losses = AssemblyLosses::new();

        assert!(losses.merged.is_empty());
        assert!(losses.discarded.is_empty());
        assert!(losses.unreadable.is_empty());
        assert!(losses.joined.is_empty());
    }
}
