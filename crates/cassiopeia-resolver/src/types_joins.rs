use crate::types_join::TypesJoin;
use ahash::AHashMap;
use cassiopeia_ngsi_ld::typings::Typings;
use std::num::NonZeroU64;

/// What the joins of one set of typings amount to across a scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinedTypings {
    /// The join a report names: the lowest id, so every run over the same source names the same id
    /// whatever order the ids were assembled in.
    pub exemplar: TypesJoin,
    /// How many ids the templates of these typings joined, the exemplar included.
    pub ids: NonZeroU64,
}

impl JoinedTypings {
    /// Counts one more join of these typings, keeping whichever exemplar ranks first.
    fn absorb(&mut self, join: TypesJoin) {
        self.ids = self.ids.saturating_add(1);
        if join.id < self.exemplar.id {
            self.exemplar = join;
        }
    }
}

/// The ids one assembly scan found entity templates of different typings joining, grouped by the
/// typings they joined.
///
/// Grouping by typings keeps a source of ten thousand joined ids to one line per pair of templates:
/// the typings and the code are the finding, and the exemplar id and the count ride along. Every
/// quantity is a sum or an order-independent pick, so the scan's parallelism and the store's id order
/// cannot change what is reported.
#[derive(Debug, Default)]
pub struct TypesJoins {
    by_typings: AHashMap<Typings, JoinedTypings>,
}

impl TypesJoins {
    /// Opens an empty tally.
    #[must_use]
    pub fn new() -> TypesJoins {
        TypesJoins::default()
    }

    /// Records one id's join under the typings it joined.
    pub fn record(&mut self, join: TypesJoin) {
        if let Some(joined) = self.by_typings.get_mut(&join.typings) {
            joined.absorb(join);
            return;
        }

        // Typings seen for the first time are the only case that keeps them twice: the map key and the
        // exemplar each hold handles on the same shared typings, which are not copied.
        self.by_typings.insert(
            join.typings.clone(),
            JoinedTypings {
                exemplar: join,
                ids: NonZeroU64::MIN,
            },
        );
    }

    /// Whether the scan found no join of different typings at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_typings.is_empty()
    }

    /// Every set of typings' joins, ordered by their exemplar ids so a report lists them the same way
    /// every run.
    #[must_use]
    pub fn into_entries(self) -> Vec<JoinedTypings> {
        let mut entries: Vec<JoinedTypings> = self.by_typings.into_values().collect();
        entries.sort_by(|first, second| first.exemplar.id.cmp(&second.exemplar.id));
        entries
    }
}

#[cfg(test)]
mod tests {
    use crate::{types_join::TypesJoin, types_joins::TypesJoins};
    use cassiopeia_ngsi_ld::{data_models::DataModels, entity::name::NameBuf, typing::Typing, typings::Typings};
    use pretty_assertions::assert_eq;
    use std::sync::Arc;

    fn typings(types: &[&str]) -> Typings {
        types
            .iter()
            .map(|entity_type| Arc::new(Typing::new(NameBuf::new(*entity_type).unwrap().into(), DataModels::default())))
            .collect()
    }

    fn join(id: &str, types: &[&str]) -> TypesJoin {
        TypesJoin {
            id: format!("urn:ngsi-ld:Place:{id}").parse().unwrap(),
            typings: typings(types),
        }
    }

    #[test]
    fn a_fresh_tally_holds_nothing() {
        assert!(TypesJoins::new().is_empty());
    }

    #[test]
    fn every_join_of_the_same_typings_counts_against_one_entry_naming_the_lowest_id() {
        let mut joins = TypesJoins::new();
        joins.record(join("b", &["Building", "Venue"]));
        joins.record(join("a", &["Building", "Venue"]));
        joins.record(join("c", &["Building", "Venue"]));

        let entries = joins.into_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].ids.get(), 3);
        assert_eq!(entries[0].exemplar.id.to_string(), "urn:ngsi-ld:Place:a");
    }

    #[test]
    fn each_set_of_typings_is_its_own_entry_ordered_by_exemplar() {
        let mut joins = TypesJoins::new();
        joins.record(join("z", &["Building", "Venue"]));
        joins.record(join("y", &["Venue", "Building"]));

        let ids: Vec<String> = joins.into_entries().into_iter().map(|entry| entry.exemplar.id.to_string()).collect();
        assert_eq!(ids, ["urn:ngsi-ld:Place:y", "urn:ngsi-ld:Place:z"]);
    }
}
