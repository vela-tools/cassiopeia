use crate::request::modified_range::{ModifiedRange, reach_back_instant};
use cassiopeia_cursor_store::cursor_name::CursorName;
use cassiopeia_time_point::{initial_point::InitialPoint, lookback::Lookback};
use chrono::{DateTime, Utc};
use getset::{CopyGetters, Getters};
use serde::{Deserialize, Serialize};

/// An incremental read, the `incremental` of `read: { incremental: { ... } }`: the selected entities
/// modified since the last successful cycle, resumed from the position its cursor keeps.
///
/// A cursor with a position is read again from a lookback behind its high-water mark, so a change
/// the broker stores late is still read; one without a position starts at the initial point, or
/// reads every selected entity once when there is none. Either way the read ends at the cycle start.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Getters, CopyGetters)]
#[serde(deny_unknown_fields)]
pub struct IncrementalRead {
    /// The cursor that keeps the read's position.
    #[getset(get = "pub")]
    cursor: CursorName,
    /// Where a cursor without a position starts; none reads every selected entity once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[getset(get_copy = "pub")]
    initial: Option<InitialPoint>,
    /// How far behind its high-water mark the read starts again: one minute, unless `lookback` says
    /// otherwise.
    #[serde(default = "default_lookback")]
    #[getset(get_copy = "pub")]
    lookback: Lookback,
}

/// How far behind its high-water mark the read starts again, unless `lookback` says otherwise: one
/// minute.
///
/// A broker stamps a change before it stores it, and the nodes of a broker cluster each stamp with
/// their own clock, so a change stamped before the mark can be stored after the read that set it.
const fn default_lookback() -> Lookback {
    const { Lookback::from_secs::<60>() }
}

impl IncrementalRead {
    /// The modification times the cycle that started at `cycle_start` reads: from the reach-back
    /// instant of `high_water`, the mark of the position the read resumes, or from the initial point
    /// when it resumes none, or from nothing when there is neither; up to the cycle start.
    #[must_use]
    pub fn range(&self, high_water: Option<DateTime<Utc>>, cycle_start: DateTime<Utc>) -> ModifiedRange {
        let start = match high_water {
            Some(high_water) => Some(reach_back_instant(high_water, self.lookback)),
            None => self.initial.map(|initial| initial.at(cycle_start)),
        };
        ModifiedRange::new(start, cycle_start)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        settings::incremental_read::{IncrementalRead, default_lookback},
        test_times::instant,
    };
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;
    use std::time::Duration;

    fn read(json: &str) -> Result<IncrementalRead, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// The start of the cycle every test reads in, 2026-12-02T10:00:00Z.
    fn cycle_start() -> DateTime<Utc> {
        instant("2026-12-02T10:00:00Z")
    }

    #[test]
    fn an_incremental_read_is_read_with_its_defaults() {
        let read = read(r#"{"cursor": "madrid-air"}"#).unwrap();

        assert_eq!(read.cursor().as_str(), "madrid-air");
        assert_eq!(read.initial(), None);
        assert_eq!(read.lookback().get(), Duration::from_mins(1));
        assert_eq!(default_lookback().get(), Duration::from_mins(1));
    }

    #[test]
    fn an_incremental_read_states_its_initial_point_and_lookback() {
        let span = read(r#"{"cursor": "a", "initial": "24h", "lookback": "5m"}"#).unwrap();
        let at_an_instant = read(r#"{"cursor": "a", "initial": "2026-12-01T00:00:00Z", "lookback": "5m"}"#).unwrap();

        assert_eq!(span.initial().map(|initial| initial.at(cycle_start())), Some(instant("2026-12-01T10:00:00Z")));
        assert_eq!(span.lookback().get(), Duration::from_mins(5));
        assert_eq!(
            at_an_instant.initial().map(|initial| initial.at(cycle_start())),
            Some(instant("2026-12-01T00:00:00Z"))
        );
    }

    #[test]
    fn malformed_incremental_settings_are_refused() {
        for json in [
            "{}",
            r#"{"cursor": "Madrid"}"#,
            r#"{"cursor": "a", "lookback": "8d"}"#,
            r#"{"cursor": "a", "initial": "0s"}"#,
            r#"{"cursor": "a", "initial": "soon"}"#,
            r#"{"cursor": "a", "since": "1h"}"#,
        ] {
            assert!(read(json).is_err(), "{json}");
        }
    }

    #[test]
    fn a_position_is_read_from_a_lookback_behind_its_mark_cut_down_to_the_whole_second() {
        let read = read(r#"{"cursor": "a", "initial": "24h"}"#).unwrap();

        let range = read.range(Some(instant("2026-12-02T09:58:10.004Z")), cycle_start());

        assert_eq!(range.start(), Some(instant("2026-12-02T09:57:10Z")));
        assert_eq!(range.end(), cycle_start());
    }

    #[test]
    fn a_cursor_without_a_position_starts_at_the_initial_point_or_nowhere() {
        let with_initial = read(r#"{"cursor": "a", "initial": "24h"}"#).unwrap();
        let without = read(r#"{"cursor": "a"}"#).unwrap();

        assert_eq!(with_initial.range(None, cycle_start()).start(), Some(instant("2026-12-01T10:00:00Z")));
        assert_eq!(without.range(None, cycle_start()).start(), None);
    }

    #[test]
    fn a_cycle_that_starts_within_a_second_ends_its_range_on_that_second() {
        let read = read(r#"{"cursor": "a"}"#).unwrap();

        assert_eq!(read.range(None, instant("2026-12-02T10:00:00.730Z")).end(), instant("2026-12-02T10:00:00Z"));
    }

    #[test]
    fn incremental_settings_round_trip_through_serialization() {
        for json in [
            r#"{"cursor":"madrid-air","lookback":"1m"}"#,
            r#"{"cursor":"madrid-air","initial":"1day","lookback":"5m"}"#,
            r#"{"cursor":"madrid-air","initial":"2026-12-01T00:00:00Z","lookback":"1m"}"#,
        ] {
            assert_eq!(serde_json::to_string(&read(json).unwrap()).unwrap(), json);
        }
    }
}
