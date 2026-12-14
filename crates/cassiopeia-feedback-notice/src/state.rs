//! The local bookkeeping feedback notices keep between runs.

use crate::{notice_count::NoticeCount, preference::Preference, run_count::RunCount, schedule::FIRST_NOTICE_AFTER_RUNS};
use chrono::{DateTime, Utc};
use getset::CopyGetters;
use serde::{Deserialize, Serialize};

/// The local bookkeeping feedback notices keep between runs.
///
/// This is everything Cassiopeia remembers about notices, and it never leaves the machine. Unknown
/// fields are rejected, so a file of a different shape is reported as unreadable instead of being
/// half understood.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, CopyGetters)]
#[serde(deny_unknown_fields)]
#[getset(get_copy = "pub")]
pub struct NoticeState {
    /// Whether notices may appear at all.
    preference: Preference,
    /// How many successful runs have completed, counted only up to the number the first notice waits
    /// for, after which the count stops changing.
    runs_completed: RunCount,
    /// When the last notice was shown, if one ever was.
    last_shown: Option<DateTime<Utc>>,
    /// How many notices have been shown, which picks the next message and trailer.
    notices_shown: NoticeCount,
}

impl NoticeState {
    /// A state with the given preference, counts, and last showing.
    #[must_use]
    pub const fn new(preference: Preference, runs_completed: RunCount, last_shown: Option<DateTime<Utc>>, notices_shown: NoticeCount) -> NoticeState {
        NoticeState {
            preference,
            runs_completed,
            last_shown,
            notices_shown,
        }
    }

    /// Records the user's choice to turn notices on or off.
    pub const fn set_preference(&mut self, preference: Preference) {
        self.preference = preference;
    }

    /// Records one more successful run.
    ///
    /// The count stops at the number the first notice waits for, so once it is reached a run leaves
    /// the state unchanged and the state file is not rewritten.
    pub fn record_run(&mut self) {
        self.runs_completed = self.runs_completed.next().min(FIRST_NOTICE_AFTER_RUNS);
    }

    /// Records that a notice was shown at `at`, which moves the walk on to the next message and
    /// trailer.
    pub const fn record_shown(&mut self, at: DateTime<Utc>) {
        self.last_shown = Some(at);
        self.notices_shown = self.notices_shown.next();
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        catalogue::CATALOGUE,
        notice::Notice,
        notice_count::NoticeCount,
        preference::Preference,
        run_count::RunCount,
        state::NoticeState,
        trailer::Trailer,
    };
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;

    fn instant(text: &str) -> DateTime<Utc> {
        text.parse().expect("the test instant must be an RFC 3339 time")
    }

    #[test]
    fn a_fresh_state_is_enabled_with_nothing_counted_and_nothing_shown() {
        let state = NoticeState::default();

        assert_eq!(state.preference(), Preference::Enabled);
        assert_eq!(state.runs_completed(), RunCount::new(0));
        assert_eq!(state.last_shown(), None);
        assert_eq!(state.notices_shown(), NoticeCount::new(0));
    }

    #[test]
    fn a_run_is_counted() {
        let mut state = NoticeState::default();
        state.record_run();
        assert_eq!(state.runs_completed(), RunCount::new(1));

        let mut state = NoticeState::new(Preference::Enabled, RunCount::new(4), None, NoticeCount::new(0));
        state.record_run();
        assert_eq!(state.runs_completed(), RunCount::new(5));
    }

    #[test]
    fn the_run_count_stops_at_the_number_the_first_notice_waits_for() {
        let before = NoticeState::new(Preference::Enabled, RunCount::new(5), None, NoticeCount::new(0));
        let mut after = before;
        after.record_run();

        assert_eq!(after, before);
    }

    #[test]
    fn showing_a_notice_records_the_time_and_counts_the_notice() {
        let at = instant("2026-12-07T09:00:00Z");
        let mut state = NoticeState::default();
        state.record_shown(at);

        assert_eq!(state.last_shown(), Some(at));
        assert_eq!(state.notices_shown(), NoticeCount::new(1));
    }

    #[test]
    fn the_notice_after_the_last_message_starts_the_catalogue_over_with_the_second_trailer() {
        let mut state = NoticeState::new(Preference::Enabled, RunCount::new(5), None, NoticeCount::new(24));
        state.record_shown(instant("2026-12-07T09:00:00Z"));

        assert_eq!(state.notices_shown(), NoticeCount::new(25));
        let notice = Notice::at(state.notices_shown());
        assert_eq!(notice.message(), &CATALOGUE[0]);
        assert_eq!(notice.trailer(), Trailer::ReplyEitherWay);
    }

    #[test]
    fn the_shown_count_stops_at_its_maximum_instead_of_overflowing() {
        let mut state = NoticeState::new(Preference::Enabled, RunCount::new(5), None, NoticeCount::new(usize::MAX));
        state.record_shown(instant("2026-12-07T09:00:00Z"));

        assert_eq!(state.notices_shown(), NoticeCount::new(usize::MAX));
    }

    #[test]
    fn turning_notices_off_records_the_preference() {
        let mut state = NoticeState::default();
        state.set_preference(Preference::Disabled);

        assert_eq!(state.preference(), Preference::Disabled);
    }

    #[test]
    fn a_state_survives_a_round_trip_through_json() -> serde_json::Result<()> {
        let state = NoticeState::new(
            Preference::Disabled,
            RunCount::new(5),
            Some(instant("2026-11-16T09:00:00Z")),
            NoticeCount::new(3),
        );

        assert_eq!(serde_json::from_str::<NoticeState>(&serde_json::to_string(&state)?)?, state);
        Ok(())
    }

    #[test]
    fn a_disabled_preference_is_read_from_its_kebab_case_word() -> serde_json::Result<()> {
        let json = r#"{"preference":"disabled","runs_completed":0,"last_shown":null,"notices_shown":0}"#;

        assert_eq!(serde_json::from_str::<NoticeState>(json)?.preference(), Preference::Disabled);
        Ok(())
    }

    #[test]
    fn a_state_with_an_unknown_field_is_rejected() {
        let json = r#"{"preference":"enabled","runs_completed":0,"last_shown":null,"notices_shown":0,"next_message":0}"#;

        assert!(serde_json::from_str::<NoticeState>(json).is_err());
    }
}
