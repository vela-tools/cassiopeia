use cassiopeia_ngsi_v2::entity::entity_key::EntityKey;
use std::collections::HashSet;

/// The entities a read of a broker has written that a later page can serve again, so it does not
/// write them twice.
///
/// A request that seeks from an instant returns the entities of that instant again, so the read
/// remembers those it noted when it last moved its seek instant, and forgets them when it moves it
/// again. An entity without a known time under the read's key can come back after any later seek,
/// since the read cannot tell where it sits, so the read remembers each until it ends. An entity
/// without a key is never remembered: it cannot be told from another.
#[derive(Debug, Default)]
pub(crate) struct RememberedEntities {
    /// The entities noted at the instant the read seeks from.
    noted: HashSet<EntityKey>,
    /// The entities met without a known time under the read's key.
    undated: HashSet<EntityKey>,
}

impl RememberedEntities {
    /// Whether the entity of `key` is remembered, so it is not written again.
    pub(crate) fn holds(&self, key: Option<&EntityKey>) -> bool {
        key.is_some_and(|key| self.noted.contains(key) || self.undated.contains(key))
    }

    /// Notes `noted`, the entities of the instant the read now seeks from, in place of those noted
    /// before.
    pub(crate) fn note(&mut self, noted: Vec<EntityKey>) {
        self.noted = noted.into_iter().collect();
    }

    /// Remembers `undated`, entities met without a known time under the read's key, until the read
    /// ends.
    pub(crate) fn add_undated(&mut self, undated: Vec<EntityKey>) {
        self.undated.extend(undated);
    }
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::remembered_entities::RememberedEntities;
    use cassiopeia_ngsi_v2::entity::entity_key::EntityKey;
    use serde_json::{Value, json};

    fn key(id: &str) -> EntityKey {
        let Value::Object(served) = json!({"id": id, "type": "T"}) else {
            panic!("expected an object");
        };
        EntityKey::of(&served).unwrap()
    }

    #[test]
    fn a_new_seek_forgets_the_entities_noted_before() {
        let mut remembered = RememberedEntities::default();
        remembered.note(vec![key("a")]);
        remembered.note(vec![key("b")]);

        assert!(!remembered.holds(Some(&key("a"))));
        assert!(remembered.holds(Some(&key("b"))));
    }

    #[test]
    fn undated_entities_are_remembered_across_seeks() {
        let mut remembered = RememberedEntities::default();
        remembered.add_undated(vec![key("u")]);
        remembered.note(vec![key("b")]);
        remembered.note(vec![key("c")]);

        assert!(remembered.holds(Some(&key("u"))));
    }

    #[test]
    fn an_entity_without_a_key_is_never_remembered() {
        assert!(!RememberedEntities::default().holds(None));
    }
}
