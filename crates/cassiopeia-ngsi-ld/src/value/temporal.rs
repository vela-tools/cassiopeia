use crate::value::types::{TemporalValue, TemporalValueType};
use chrono::{DateTime, Utc};

impl TemporalValue {
    /// The time value of the data type `kind` names at `instant` (ETSI GS CIM 009 v1.9.1 clause
    /// 4.6.3).
    #[must_use]
    pub const fn new(kind: TemporalValueType, instant: DateTime<Utc>) -> TemporalValue {
        match kind {
            TemporalValueType::DateTime => TemporalValue::DateTime(instant),
            TemporalValueType::Date => TemporalValue::Date(instant),
            TemporalValueType::Time => TemporalValue::Time(instant),
        }
    }

    /// The instant the value holds, whose date, time of day, or both its data type writes.
    #[must_use]
    pub const fn instant(&self) -> DateTime<Utc> {
        match *self {
            TemporalValue::DateTime(instant) | TemporalValue::Date(instant) | TemporalValue::Time(instant) => instant,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::value::types::{TemporalValue, TemporalValueType};
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_time_value_holds_its_instant_under_the_data_type_it_is_made_of() {
        let instant = Utc.with_ymd_and_hms(2026, 4, 3, 22, 0, 20).unwrap();

        assert_eq!(TemporalValue::new(TemporalValueType::Date, instant), TemporalValue::Date(instant));
        assert_eq!(TemporalValue::new(TemporalValueType::Time, instant).instant(), instant);
        assert_eq!(TemporalValue::new(TemporalValueType::DateTime, instant).instant(), instant);
    }
}
