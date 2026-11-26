use crate::{entity_site::EntitySite, sited::Sited};
use derive_where::derive_where;
use indexmap::Equivalent;

/// A [`Sited`] declaration that borrows its parts, so a sink can find a record without owning the
/// entity or the declaration.
///
/// Its derived `Hash` feeds the same fields in the same order as [`Sited`]'s, a reference hashing as
/// the value it points at, so the two agree on every key, as [`Equivalent`] requires.
#[derive(Debug, Hash)]
#[derive_where(Clone, Copy)]
pub struct SitedRef<'a, K> {
    /// The entity the declaration is declared in, for a mapping format v5 document.
    entity: Option<&'a EntitySite>,
    /// The declaration.
    declaration: &'a K,
}

impl<'a, K> SitedRef<'a, K> {
    /// The declaration `declaration` of the entity `entity`, if it is named by one.
    #[must_use]
    pub const fn new(entity: Option<&'a EntitySite>, declaration: &'a K) -> SitedRef<'a, K> {
        SitedRef { entity, declaration }
    }
}

impl<K: Clone> SitedRef<'_, K> {
    /// The owned key a new record is filed under.
    #[must_use]
    pub fn to_owned_sited(self) -> Sited<K> {
        // A sink outlives the entity and the declaration it borrows them from, so the key must own
        // them; only the first record of a declaration pays for this.
        Sited::new(self.entity.cloned(), self.declaration.clone())
    }
}

// `Equivalent` has no derive: it relates two distinct types, which is what lets a sink look a
// record up by a borrowed key.
impl<K: PartialEq> Equivalent<Sited<K>> for SitedRef<'_, K> {
    fn equivalent(&self, key: &Sited<K>) -> bool {
        self.entity == key.entity().as_ref() && *self.declaration == *key.declaration()
    }
}

#[cfg(test)]
mod tests {
    use crate::{entity_site::EntitySite, sited::Sited, sited_ref::SitedRef};
    use cassiopeia_mapping::{document::entity_label::EntityLabel, template::item_position::ItemPosition};
    use cassiopeia_ngsi_ld::entity::name::NameBuf;
    use indexmap::Equivalent;
    use pretty_assertions::assert_eq;
    use std::hash::{BuildHasher, RandomState};

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).expect("valid name")
    }

    fn models(index: usize) -> EntitySite {
        EntitySite::new(EntityLabel::new("models").expect("valid label"), Some(ItemPosition::of_index(index)))
    }

    #[test]
    fn a_borrowed_key_is_equivalent_to_and_hashes_like_its_owned_key() {
        let (site, code) = (models(1), name("code"));
        let hasher = RandomState::new();

        for borrowed in [SitedRef::new(Some(&site), &code), SitedRef::new(None, &code)] {
            let owned = borrowed.to_owned_sited();

            assert!(borrowed.equivalent(&owned));
            assert_eq!(hasher.hash_one(borrowed), hasher.hash_one(&owned));
        }
    }

    #[test]
    fn a_borrowed_key_is_not_equivalent_to_another_entity_item_or_declaration() {
        let (site, code) = (models(1), name("code"));
        let borrowed = SitedRef::new(Some(&site), &code);

        assert!(!borrowed.equivalent(&Sited::new(Some(models(2)), name("code"))));
        assert!(!borrowed.equivalent(&Sited::new(None, name("code"))));
        assert!(!borrowed.equivalent(&Sited::new(Some(models(1)), name("name"))));
        assert!(!SitedRef::new(None, &code).equivalent(&Sited::new(Some(models(1)), name("code"))));
    }
}
