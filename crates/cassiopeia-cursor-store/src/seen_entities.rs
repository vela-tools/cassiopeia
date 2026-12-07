use chrono::{DateTime, Utc};
use derive_more::From;
use derive_where::derive_where;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Written entities by key `K`, each with the time it was last written for: those a read position
/// has seen, or those one cycle wrote for it.
///
/// A read that resumes starts a lookback behind its high-water mark, so it meets again entities it
/// wrote before. It drops one it has seen, which each kind of input tells by the key it identifies an
/// entity by: an Observation's id, or an NGSI-v2 entity's id, type and service path together with the
/// time it was last modified. Times are compared as instants.
///
/// An entity written again takes the time of that write, earlier or later than the one it had: the
/// last write is the state the destination holds. The nodes of a broker cluster stamp with their own
/// clocks, so a change can carry an earlier time than the state it replaced, and keeping the later
/// time would find that change unseen, and write it again, in every cycle that reaches it.
#[derive(Debug, Clone, PartialEq, Eq, From, Serialize, Deserialize)]
#[derive_where(Default)]
#[serde(transparent, bound(serialize = "K: Serialize", deserialize = "K: Deserialize<'de> + Ord"))]
pub struct SeenEntities<K>(BTreeMap<K, DateTime<Utc>>);

impl<K: Ord> SeenEntities<K> {
    /// Adds the entity `key`, written for the time `time`. An entity added again takes the time it
    /// was added with last.
    pub fn insert(&mut self, key: K, time: DateTime<Utc>) {
        self.0.insert(key, time);
    }

    /// Whether the entity `key` is among these, whatever its time.
    #[must_use]
    pub fn contains(&self, key: &K) -> bool {
        self.0.contains_key(key)
    }

    /// Whether the entity `key` is among these with the time `time`, so it has not changed since it
    /// was written.
    #[must_use]
    pub fn has_seen(&self, key: &K, time: DateTime<Utc>) -> bool {
        self.0.get(key) == Some(&time)
    }

    /// The latest time among these, or `None` when there are none.
    #[must_use]
    pub fn latest(&self) -> Option<DateTime<Utc>> {
        self.0.values().max().copied()
    }

    /// How many entities these are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The entities, by key, each with its time.
    pub fn iter(&self) -> impl Iterator<Item = (&K, DateTime<Utc>)> {
        self.0.iter().map(|(key, time)| (key, *time))
    }

    /// Adds every entity of `written`, each at the time it was written for there, which an entity
    /// among these already takes in place of its own.
    pub fn join(&mut self, written: SeenEntities<K>) {
        self.0.extend(written.0);
    }

    /// Keeps only the entities whose time is at or after `earliest`.
    pub fn keep_from(&mut self, earliest: DateTime<Utc>) {
        self.0.retain(|_, time| *time >= earliest);
    }

    /// Moves a position whose high-water mark is `high_water` and which has seen these past
    /// `written`, and returns its new mark: the later of `high_water` and the latest time of
    /// `written`. These become the entities seen before and those written together, each entity of
    /// `written` at the time it was written for, then only those at or after the instant `reach_back`
    /// gives for the new mark.
    ///
    /// The mark never moves back: an entity written for an earlier time is remembered as seen, behind
    /// it.
    pub fn advance(&mut self, high_water: DateTime<Utc>, written: SeenEntities<K>, reach_back: impl FnOnce(DateTime<Utc>) -> DateTime<Utc>) -> DateTime<Utc> {
        let high_water = written.latest().map_or(high_water, |latest| high_water.max(latest));
        self.join(written);
        self.keep_from(reach_back(high_water));
        high_water
    }
}

#[cfg(test)]
mod tests {
    use crate::seen_entities::SeenEntities;
    use chrono::{DateTime, TimeDelta, Utc};
    use pretty_assertions::assert_eq;
    use std::collections::BTreeMap;

    /// The instant `time` on 2026-12-02, in UTC, such as `09:58:10.004`.
    fn at(time: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(&format!("2026-12-02T{time}Z")).unwrap().to_utc()
    }

    /// The entities `seen`, each with the time given for it.
    fn seen(entities: &[(&'static str, &str)]) -> SeenEntities<&'static str> {
        SeenEntities::from(entities.iter().map(|(key, time)| (*key, at(time))).collect::<BTreeMap<_, _>>())
    }

    /// The instant a minute before `mark`.
    fn a_minute_before(mark: DateTime<Utc>) -> DateTime<Utc> {
        mark - TimeDelta::minutes(1)
    }

    #[test]
    fn an_entity_is_seen_only_at_the_time_it_was_written_for() {
        let seen = seen(&[("a", "09:58:10.004")]);

        assert!(seen.has_seen(&"a", at("09:58:10.004")));
        assert!(!seen.has_seen(&"a", at("09:58:50")));
        assert!(!seen.has_seen(&"b", at("09:58:10.004")));
        assert!(seen.contains(&"a"));
        assert!(!seen.contains(&"b"));
    }

    #[test]
    fn an_entity_written_again_takes_the_time_it_was_written_for_last() {
        let mut inserted = seen(&[("a", "09:58:50")]);
        inserted.insert("a", at("09:58:10"));
        let mut joined = seen(&[("a", "09:58:10"), ("b", "09:58:50")]);
        joined.join(seen(&[("a", "09:58:50"), ("b", "09:58:10")]));

        assert_eq!(inserted, seen(&[("a", "09:58:10")]));
        assert_eq!(joined, seen(&[("a", "09:58:50"), ("b", "09:58:10")]));
    }

    #[test]
    fn the_latest_time_is_the_greatest_whatever_the_keys() {
        assert_eq!(seen(&[("a", "09:59:41.512"), ("b", "09:58:10")]).latest(), Some(at("09:59:41.512")));
        assert_eq!(SeenEntities::<&str>::default().latest(), None);
    }

    #[test]
    fn entities_before_the_earliest_time_are_dropped_and_those_at_it_kept() {
        let mut kept = seen(&[("a", "09:58:40.999"), ("b", "09:58:41")]);
        kept.keep_from(at("09:58:41"));

        assert_eq!(kept, seen(&[("b", "09:58:41")]));
    }

    #[test]
    fn advancing_moves_the_mark_forward_only_and_forgets_what_is_behind_its_reach() {
        let mut moved = seen(&[("a", "09:58:10"), ("b", "09:57:30")]);
        let mut late = seen(&[("a", "10:00:00")]);

        let forward = moved.advance(at("09:58:10"), seen(&[("c", "09:59:41.512")]), a_minute_before);
        let kept = late.advance(at("10:00:00"), seen(&[("b", "09:59:30")]), a_minute_before);

        assert_eq!((forward, moved), (at("09:59:41.512"), seen(&[("c", "09:59:41.512")])));
        assert_eq!((kept, late), (at("10:00:00"), seen(&[("a", "10:00:00"), ("b", "09:59:30")])));
    }

    #[test]
    fn seen_entities_are_stored_as_a_map_of_their_keys_to_their_times() {
        let stored = serde_json::to_string(&seen(&[("a", "09:58:10")])).unwrap();

        assert_eq!(stored, r#"{"a":"2026-12-02T09:58:10Z"}"#);
        assert_eq!(serde_json::from_str::<SeenEntities<String>>(&stored).unwrap().len(), 1);
    }
}
