use crate::relationship_store::store::StoredRelationships;
use cassiopeia_ir::source_position::SourcePosition;
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
use foldhash::fast::RandomState;
use indexmap::IndexMap;

/// One parent's relationships, joined from the targets its fragments gave, read in the order of the
/// source.
///
/// The records of one entity often repeat the targets they share, so a target an earlier fragment
/// already gave is left out, and the entity links it at the place of the earliest fragment that names
/// it. One fragment's own repeats are kept: a `ListRelationship`'s `objectList` is an ordered list
/// (ETSI GS CIM 009 v1.9.1 clause 4.5.22), so a route that passes one stop twice names it twice. The
/// keys hash as [`StoredRelationships`] says.
#[derive(Debug, Default)]
pub(crate) struct SourceOrderJoin(IndexMap<String, JoinedTargets, RandomState>);

/// The targets one relationship key collects, in the order of the source.
#[derive(Debug, Default)]
struct JoinedTargets {
    /// Each distinct target, with the position of the fragment that first gave it. The targets are
    /// URIs read from source data, so the map keeps the standard library's seeded hasher.
    distinct: IndexMap<NgsiLdUri, SourcePosition>,
    /// The targets in order, each as its place among `distinct`.
    order: Vec<usize>,
}

impl SourceOrderJoin {
    /// Adds `target`, which the fragment at `position` gave under `key`, after every target given
    /// before it. The targets are given in the order of the source: by position, and one fragment's
    /// in the order it gave them.
    pub(crate) fn give(&mut self, key: &str, target: NgsiLdUri, position: SourcePosition) {
        // A key already met takes the target without allocating its text again.
        if let Some(known) = self.0.get_mut(key) {
            known.give(target, position);
        } else {
            let mut targets = JoinedTargets::default();
            targets.give(target, position);
            self.0.insert(key.to_owned(), targets);
        }
    }

    /// The relationships joined, the keys in the order the source first names them and each key's
    /// targets in the order of the source.
    pub(crate) fn into_relationships(self) -> StoredRelationships {
        self.0.into_iter().map(|(key, targets)| (key, targets.into_targets())).collect()
    }
}

impl JoinedTargets {
    /// Adds `target`, given by the fragment at `position`, unless an earlier fragment gave it.
    fn give(&mut self, target: NgsiLdUri, position: SourcePosition) {
        match self.distinct.get_full(&target) {
            // Every fragment after the first to give a target comes later in the source, so only the
            // first gives it again.
            Some((place, _, first)) if *first == position => self.order.push(place),
            Some(_) => {}
            None => {
                let (place, _) = self.distinct.insert_full(target, position);
                self.order.push(place);
            }
        }
    }

    /// The targets in order.
    fn into_targets(self) -> Vec<NgsiLdUri> {
        let JoinedTargets { distinct, order } = self;
        let distinct = distinct.into_keys();
        // Without a repeat, every target stands at the place it was first given at.
        if order.len() == distinct.len() {
            return distinct.collect();
        }
        let distinct: Vec<NgsiLdUri> = distinct.collect();
        // A fragment that repeats a target lists it once per repeat, each its own copy.
        order.into_iter().filter_map(|place| distinct.get(place).cloned()).collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::relationship_store::source_order_join::SourceOrderJoin;
    use cassiopeia_ir::source_position::SourcePosition;
    use pretty_assertions::assert_eq;

    /// What joining the targets `given`, each a key, a target and the record of the first input whose
    /// fragment gave it, gives: each key with its targets, in order.
    fn joined(given: &[(&str, &str, usize)]) -> Vec<(String, Vec<String>)> {
        let mut join = SourceOrderJoin::default();
        for (key, target, record) in given {
            join.give(key, target.parse().unwrap(), SourcePosition::first_of(0).advanced(*record));
        }
        join.into_relationships()
            .into_iter()
            .map(|(key, targets)| (key, targets.iter().map(ToString::to_string).collect()))
            .collect()
    }

    fn owned(key: &str, targets: &[&str]) -> (String, Vec<String>) {
        (key.to_owned(), targets.iter().map(|target| (*target).to_owned()).collect())
    }

    #[test]
    fn each_key_keeps_its_first_place_and_each_target_the_place_of_the_earliest_fragment_naming_it() {
        assert_eq!(
            joined(&[
                ("servedBy", "urn:ngsi-ld:Line:U2", 0),
                ("zone", "urn:ngsi-ld:Zone:Z1", 0),
                ("servedBy", "urn:ngsi-ld:Line:U1", 1),
                ("servedBy", "urn:ngsi-ld:Line:U2", 1),
            ]),
            [
                owned("servedBy", &["urn:ngsi-ld:Line:U2", "urn:ngsi-ld:Line:U1"]),
                owned("zone", &["urn:ngsi-ld:Zone:Z1"]),
            ]
        );
    }

    #[test]
    fn one_fragment_s_repeats_are_kept_while_a_later_fragment_s_are_left_out() {
        assert_eq!(
            joined(&[
                ("route", "urn:ngsi-ld:Stop:A", 0),
                ("route", "urn:ngsi-ld:Stop:B", 0),
                ("route", "urn:ngsi-ld:Stop:A", 0),
                ("route", "urn:ngsi-ld:Stop:A", 1),
                ("route", "urn:ngsi-ld:Stop:C", 1),
                ("route", "urn:ngsi-ld:Stop:C", 1),
                ("route", "urn:ngsi-ld:Stop:C", 2),
            ]),
            [owned(
                "route",
                &[
                    "urn:ngsi-ld:Stop:A",
                    "urn:ngsi-ld:Stop:B",
                    "urn:ngsi-ld:Stop:A",
                    "urn:ngsi-ld:Stop:C",
                    "urn:ngsi-ld:Stop:C"
                ]
            )]
        );
    }
}
