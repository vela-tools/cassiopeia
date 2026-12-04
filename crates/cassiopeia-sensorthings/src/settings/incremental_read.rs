use cassiopeia_cursor_store::cursor_name::CursorName;
use cassiopeia_time_point::{initial_point::InitialPoint, lookback::Lookback, reach_back::reach_back};
use chrono::{DateTime, Utc};
use getset::{CopyGetters, Getters};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// An incremental read, the `incremental` of `read: { incremental: { ... } }`: every reading a data
/// stream gained since the last successful cycle, resumed from the position its cursor keeps.
///
/// A data stream with a position is read again from a lookback behind its high-water mark, so a
/// reading the server uploads late is still read; one without a position starts at the initial
/// point. Either way the read ends at the cycle start.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Getters, CopyGetters)]
#[serde(deny_unknown_fields)]
pub struct IncrementalRead {
    /// The cursor that keeps the read's positions.
    #[getset(get = "pub")]
    cursor: CursorName,
    /// Where a data stream without a position starts: 24 hours before the cycle start, unless
    /// `initial` says otherwise.
    #[serde(default = "default_initial")]
    #[getset(get_copy = "pub")]
    initial: InitialPoint,
    /// How far behind its high-water mark each data stream is read again: one hour, unless
    /// `lookback` says otherwise.
    #[serde(default = "default_lookback")]
    #[getset(get_copy = "pub")]
    lookback: Lookback,
}

/// Where a data stream without a position starts, unless `initial` says otherwise: 24 hours before
/// the cycle start.
const fn default_initial() -> InitialPoint {
    const { InitialPoint::before_secs::<{ Duration::from_hours(24).as_secs() }>() }
}

/// How far behind its high-water mark a data stream is read again, unless `lookback` says otherwise:
/// one hour.
///
/// A server that uploads a reading late gives it an earlier `phenomenonTime` than readings already
/// read, so only a read that reaches back that far finds it.
const fn default_lookback() -> Lookback {
    const { Lookback::from_secs::<{ Duration::from_hours(1).as_secs() }>() }
}

impl IncrementalRead {
    /// Where a data stream is read from in the cycle that started at `cycle_start`: a lookback
    /// behind `high_water`, its high-water mark, or the initial point when it has none.
    #[must_use]
    pub fn start(&self, high_water: Option<DateTime<Utc>>, cycle_start: DateTime<Utc>) -> DateTime<Utc> {
        match high_water {
            Some(high_water) => reach_back(high_water, self.lookback.get()),
            None => self.initial.at(cycle_start),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::settings::incremental_read::IncrementalRead;
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;
    use std::time::Duration;

    fn instant(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().to_utc()
    }

    fn read(json: &str) -> Result<IncrementalRead, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// The start of the cycle every test reads in, 2026-11-12T10:00:00Z.
    fn cycle_start() -> DateTime<Utc> {
        instant("2026-11-12T10:00:00Z")
    }

    #[test]
    fn incremental_settings_default_their_initial_point_and_lookback() {
        let read = read(r#"{"cursor": "rivm-air"}"#).unwrap();

        assert_eq!(read.cursor().as_str(), "rivm-air");
        assert_eq!(read.initial().at(cycle_start()), instant("2026-11-11T10:00:00Z"));
        assert_eq!(read.lookback().get(), Duration::from_hours(1));
    }

    #[test]
    fn a_lookback_over_seven_days_is_refused() {
        assert_eq!(
            read(r#"{"cursor": "a", "lookback": "7d"}"#).unwrap().lookback().get(),
            Duration::from_hours(7 * 24)
        );
        assert_eq!(read(r#"{"cursor": "a", "lookback": "0s"}"#).unwrap().lookback().get(), Duration::ZERO);

        let error = read(r#"{"cursor": "a", "lookback": "8d"}"#).unwrap_err();

        assert!(error.to_string().contains("`lookback` is at most 7d, not 8days"), "{error}");
    }

    #[test]
    fn malformed_incremental_settings_are_refused() {
        for json in [
            "{}",
            r#"{"cursor": "Rivm"}"#,
            r#"{"cursor": "a", "since": "1h"}"#,
            r#"{"cursor": "a", "initial": "soon"}"#,
            r#"{"cursor": "a", "lookback": "soon"}"#,
        ] {
            assert!(read(json).is_err(), "{json}");
        }
    }

    #[test]
    fn a_known_stream_starts_a_lookback_behind_its_high_water_and_a_new_one_at_the_initial_point() {
        let read = read(r#"{"cursor": "a", "initial": "2026-11-01T00:00:00Z", "lookback": "30m"}"#).unwrap();

        assert_eq!(
            read.start(Some(instant("2026-11-12T09:00:00Z")), cycle_start()),
            instant("2026-11-12T08:30:00Z")
        );
        assert_eq!(read.start(None, cycle_start()), instant("2026-11-01T00:00:00Z"));
    }

    #[test]
    fn incremental_settings_round_trip_through_serialization() {
        for json in [
            r#"{"cursor":"rivm-air","initial":"1day","lookback":"1h"}"#,
            r#"{"cursor":"rivm-air","initial":"2026-01-01T00:00:00Z","lookback":"30m"}"#,
        ] {
            assert_eq!(serde_json::to_string(&read(json).unwrap()).unwrap(), json);
        }
    }

    #[test]
    fn an_omitted_lookback_is_the_same_setting_as_one_of_an_hour() {
        let omitted = read(r#"{"cursor":"rivm-air"}"#).unwrap();

        assert_eq!(omitted, read(r#"{"cursor":"rivm-air","lookback":"1h"}"#).unwrap());
        assert_eq!(
            serde_json::to_string(&omitted).unwrap(),
            r#"{"cursor":"rivm-air","initial":"1day","lookback":"1h"}"#
        );
    }
}
