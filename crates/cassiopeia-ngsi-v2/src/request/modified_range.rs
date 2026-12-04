use cassiopeia_time_point::{lookback::Lookback, reach_back::reach_back};
use chrono::{DateTime, SubsecRound, Utc};
use getset::CopyGetters;

/// The modification times one cycle of an incremental read asks a broker for: from its start, when
/// it has one, up to but not including its end, both whole seconds.
///
/// Orion older than 2.5.0 keeps its times in whole seconds, so an entity changed twice within one
/// second keeps one modification time. A read whose range ended inside that second would read the
/// first change and take the second for it. A range that ends on a whole second never ends inside
/// one, so both bounds are cut down to the whole second when the range is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, CopyGetters)]
#[getset(get_copy = "pub")]
pub struct ModifiedRange {
    /// The earliest modification time read; none reads every entity modified before the end.
    start: Option<DateTime<Utc>>,
    /// The modification time every entity read was modified before.
    end: DateTime<Utc>,
}

impl ModifiedRange {
    /// The range from `start`, when it is given, to `end`, each cut down to the whole second.
    ///
    /// A start before the Unix epoch, as an initial point that reaches back further gives, is no
    /// start: a broker stamps no entity before it, so the same entities are read, and a start before the
    /// year 0 would be written in a form no broker reads.
    #[must_use]
    pub fn new(start: Option<DateTime<Utc>>, end: DateTime<Utc>) -> ModifiedRange {
        ModifiedRange {
            start: start.filter(|start| *start >= DateTime::UNIX_EPOCH).map(whole_second),
            end: whole_second(end),
        }
    }
}

/// The instant a read reaches back to from `high_water`, a cursor's high-water mark: `lookback`
/// before it, cut down to the whole second.
///
/// Both the start of the range a position is read from and the seen entities a cursor keeps are
/// bounded by it, so the two cannot disagree.
#[must_use]
pub fn reach_back_instant(high_water: DateTime<Utc>, lookback: Lookback) -> DateTime<Utc> {
    whole_second(reach_back(high_water, lookback.get()))
}

/// `instant`, cut down to the whole second.
fn whole_second(instant: DateTime<Utc>) -> DateTime<Utc> {
    instant.trunc_subsecs(0)
}

#[cfg(test)]
mod tests {
    use crate::{
        request::modified_range::{ModifiedRange, reach_back_instant},
        test_times::instant,
    };
    use cassiopeia_time_point::lookback::Lookback;
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;
    use std::time::Duration;

    fn lookback(span: Duration) -> Lookback {
        Lookback::try_from(span).unwrap()
    }

    #[test]
    fn the_bounds_of_an_incremental_request_are_whole_seconds() {
        let range = ModifiedRange::new(None, instant("2026-12-02T10:00:00.730Z"));

        assert_eq!(range.end(), instant("2026-12-02T10:00:00Z"));
        assert_eq!(range.start(), None);
        assert_eq!(
            reach_back_instant(instant("2026-12-02T09:58:10.004Z"), lookback(Duration::from_millis(1500))),
            instant("2026-12-02T09:58:08Z")
        );
    }

    #[test]
    fn a_range_start_is_cut_down_to_the_whole_second() {
        let range = ModifiedRange::new(Some(instant("2026-12-01T10:00:00.999Z")), instant("2026-12-02T10:00:00Z"));

        assert_eq!(range.start(), Some(instant("2026-12-01T10:00:00Z")));
    }

    #[test]
    fn the_reach_back_instant_is_the_lookback_before_the_mark_cut_down_to_the_whole_second() {
        assert_eq!(
            reach_back_instant(instant("2026-12-02T09:58:10.004Z"), lookback(Duration::from_mins(1))),
            instant("2026-12-02T09:57:10Z")
        );
    }

    #[test]
    fn a_start_before_the_unix_epoch_is_no_start() {
        let range = ModifiedRange::new(Some(DateTime::<Utc>::MIN_UTC), instant("2026-12-02T10:00:00Z"));
        let at_the_epoch = ModifiedRange::new(Some(DateTime::UNIX_EPOCH), instant("2026-12-02T10:00:00Z"));

        assert_eq!(range.start(), None);
        assert_eq!(at_the_epoch.start(), Some(DateTime::UNIX_EPOCH));
    }

    #[test]
    fn a_lookback_past_the_earliest_instant_reaches_back_to_it() {
        assert_eq!(
            reach_back_instant(DateTime::<Utc>::MIN_UTC, lookback(Duration::from_secs(1))),
            DateTime::<Utc>::MIN_UTC
        );
    }
}
