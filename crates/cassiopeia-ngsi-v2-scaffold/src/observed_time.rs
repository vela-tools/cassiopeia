use serde_json::{Map, Value};

/// The metadata FIWARE's device agents write a measurement's time under.
pub(crate) const TIME_INSTANT: &str = "TimeInstant";

/// The metadata Orion's own documentation writes a measurement's time under.
pub(crate) const TIMESTAMP: &str = "timestamp";

/// Which metadata an attribute's observed time is read from (ETSI GS CIM 009 v1.9.1 clause 4.8).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ObservedAtSource {
    /// No entity carried either metadata: the attribute has no `observedAt`.
    #[default]
    None,
    /// `TimeInstant`.
    TimeInstant,
    /// `timestamp`.
    Timestamp,
    /// `TimeInstant` where an entity carries it, else `timestamp`: some entities carried one and some
    /// the other.
    Either,
}

impl ObservedAtSource {
    /// The source of the entities this one was read from and of an entity whose time is read from
    /// `next`.
    const fn and(self, next: ObservedAtSource) -> ObservedAtSource {
        match (self, next) {
            (ObservedAtSource::None, source) | (source, ObservedAtSource::None) => source,
            (ObservedAtSource::TimeInstant, ObservedAtSource::TimeInstant) => ObservedAtSource::TimeInstant,
            (ObservedAtSource::Timestamp, ObservedAtSource::Timestamp) => ObservedAtSource::Timestamp,
            (ObservedAtSource::Either, ObservedAtSource::TimeInstant | ObservedAtSource::Timestamp | ObservedAtSource::Either)
            | (ObservedAtSource::TimeInstant, ObservedAtSource::Timestamp | ObservedAtSource::Either)
            | (ObservedAtSource::Timestamp, ObservedAtSource::TimeInstant | ObservedAtSource::Either) => ObservedAtSource::Either,
        }
    }
}

/// Whether an entity carried an attribute's time under both `TimeInstant` and `timestamp`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BothTimes {
    /// No entity did.
    #[default]
    NotSeen,
    /// An entity did.
    Seen,
}

/// Under which metadata the entities of a type carried an attribute's observed time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObservedTime {
    /// Which metadata the time is read from, by the entities seen so far.
    source: ObservedAtSource,
    /// Whether an entity carried both.
    both: BothTimes,
}

impl ObservedTime {
    /// Adds the metadata `metadata` one entity served the attribute with. An entity that carries both
    /// is read from `TimeInstant`.
    pub(crate) fn observe(&mut self, metadata: &Map<String, Value>) {
        let carries = |name: &str| metadata.get(name).is_some_and(Value::is_object);
        let read = match (carries(TIME_INSTANT), carries(TIMESTAMP)) {
            (true, true) => {
                self.both = BothTimes::Seen;
                ObservedAtSource::TimeInstant
            }
            (true, false) => ObservedAtSource::TimeInstant,
            (false, true) => ObservedAtSource::Timestamp,
            (false, false) => ObservedAtSource::None,
        };
        self.source = self.source.and(read);
    }

    /// Which metadata the attribute's observed time is read from: an attribute that carries both is
    /// read from `TimeInstant`, and one carried under each in different entities from either.
    #[must_use]
    pub const fn source(&self) -> ObservedAtSource {
        self.source
    }

    /// Whether an entity carried both metadata.
    #[must_use]
    pub const fn both(&self) -> BothTimes {
        self.both
    }
}

#[cfg(test)]
mod tests {
    use crate::observed_time::{BothTimes, ObservedAtSource, ObservedTime};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};

    fn observed(metadata: &[Value]) -> ObservedTime {
        let mut time = ObservedTime::default();
        for served in metadata {
            let Value::Object(served) = served else {
                panic!("expected an object");
            };
            time.observe(served);
        }
        time
    }

    fn time(value: &str) -> Value {
        json!({"type": "DateTime", "value": value})
    }

    #[test]
    fn one_name_alone_is_read_as_it_is() {
        assert_eq!(observed(&[json!({"TimeInstant": time("a")})]).source(), ObservedAtSource::TimeInstant);
        assert_eq!(observed(&[json!({"timestamp": time("a")})]).source(), ObservedAtSource::Timestamp);
        assert_eq!(observed(&[json!({"unitCode": {"value": "GQ"}})]).source(), ObservedAtSource::None);
        assert_eq!(ObservedTime::default().source(), ObservedAtSource::None);
    }

    #[test]
    fn one_name_here_and_the_other_there_is_read_from_either() {
        let time = observed(&[json!({"TimeInstant": time("a")}), json!({"timestamp": time("b")})]);

        assert_eq!(time.source(), ObservedAtSource::Either);
        assert_eq!(time.both(), BothTimes::NotSeen);
    }

    #[test]
    fn both_in_one_entity_are_read_from_time_instant() {
        let time = observed(&[json!({"TimeInstant": time("a"), "timestamp": time("b")})]);

        assert_eq!(time.source(), ObservedAtSource::TimeInstant);
        assert_eq!(time.both(), BothTimes::Seen);
    }

    #[test]
    fn both_in_one_entity_and_timestamp_alone_in_another_are_read_from_either() {
        let time = observed(&[json!({"TimeInstant": time("a"), "timestamp": time("b")}), json!({"timestamp": time("c")})]);

        assert_eq!(time.source(), ObservedAtSource::Either);
        assert_eq!(time.both(), BothTimes::Seen);
    }

    #[test]
    fn an_entity_without_either_changes_nothing() {
        let time = observed(&[json!({"timestamp": time("a")}), json!({}), json!({"timestamp": time("b")})]);

        assert_eq!(time.source(), ObservedAtSource::Timestamp);
    }

    #[test]
    fn a_metadata_that_is_no_object_is_not_carried() {
        assert_eq!(
            observed(&[Value::Object(Map::from_iter([("TimeInstant".to_owned(), json!(5))]))]).source(),
            ObservedAtSource::None
        );
    }
}
