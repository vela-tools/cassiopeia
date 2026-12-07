use crate::{cursor_reset::reset_target, error::Result};
use cassiopeia_cursor_store::cursor_name::CursorName;
use cassiopeia_ngsi_v2_cursor::{broker_tenant::BrokerTenant, committed_cursor::CommittedCursor, cursor_store::NgsiV2CursorStore};
use cassiopeia_time_point::time_point::TimePoint;
use chrono::Utc;
use getset::Getters;
use std::path::{Path, PathBuf};

/// What an NGSI-v2 cursor keeps, as `cassiopeia ngsi-v2 cursor list` lists it and `cassiopeia
/// ngsi-v2 cursor show` shows it: the broker and the tenant its position was read from, its position
/// and the selection it recorded.
#[derive(Debug, Getters)]
#[getset(get = "pub")]
pub struct NgsiV2CursorContents {
    /// The cursor.
    cursor: CursorName,
    /// The broker and the tenant its position was read from.
    broker: BrokerTenant,
    /// Its position and the selection it recorded, each when it holds one.
    committed: CommittedCursor,
}

/// Lists the NGSI-v2 cursors in the cursors folder `folder`, by ascending name, leaving out the
/// cursors of other kinds of input.
///
/// # Errors
///
/// Returns [`CliError::NgsiV2Cursor`](crate::error::CliError::NgsiV2Cursor) when the folder cannot
/// be read, or when a cursor in it cannot be opened or read, a cursor a running job holds among
/// them.
pub fn list_ngsi_v2_cursors(folder: &Path) -> Result<Vec<NgsiV2CursorContents>> {
    NgsiV2CursorStore::list(folder)?.map(|store| NgsiV2CursorContents::of(&store?)).collect()
}

/// What the NGSI-v2 cursor `cursor` of the cursors folder `folder` keeps.
///
/// # Errors
///
/// Returns [`CliError::NgsiV2Cursor`](crate::error::CliError::NgsiV2Cursor) when the folder holds
/// no such cursor, when the cursor belongs to another kind of input, or when it cannot be opened or
/// read, as while a running job holds it.
pub fn show_ngsi_v2_cursor(folder: &Path, cursor: &CursorName) -> Result<NgsiV2CursorContents> {
    NgsiV2CursorContents::of(&open(folder, cursor)?)
}

/// Resets the position of the NGSI-v2 cursor `cursor` of the cursors folder `folder`: removes it
/// without `to`, so the next cycle starts at the input's initial point again, or sets its
/// high-water mark to the instant `to` names now and forgets the entities it has seen. The cursor
/// keeps its API root, its tenant and the selection it recorded. Returns the file of the store it
/// changed.
///
/// # Errors
///
/// Returns [`CliError::ResetTargetAfterNow`](crate::error::CliError::ResetTargetAfterNow) when `to`
/// names an instant after now, and [`CliError::NgsiV2Cursor`](crate::error::CliError::NgsiV2Cursor)
/// when the folder holds no such cursor, when the cursor belongs to another kind of input, or when
/// it cannot be opened or written, as while a running job holds it. The cursor is then left as it
/// was.
pub fn reset_ngsi_v2_cursor(folder: &Path, cursor: &CursorName, to: Option<TimePoint>) -> Result<PathBuf> {
    let target = reset_target(to, Utc::now())?;
    let store = open(folder, cursor)?;
    store.reset(target)?;
    Ok(store.path().to_owned())
}

impl NgsiV2CursorContents {
    /// What `store` keeps.
    fn of(store: &NgsiV2CursorStore) -> Result<NgsiV2CursorContents> {
        Ok(NgsiV2CursorContents {
            committed: store.committed()?,
            // The contents outlive the store they were read from.
            cursor: store.cursor().clone(),
            broker: store.broker().clone(),
        })
    }
}

/// Opens the NGSI-v2 cursor `cursor` of the cursors folder `folder`, which must exist, for
/// inspection.
fn open(folder: &Path, cursor: &CursorName) -> Result<NgsiV2CursorStore> {
    // The store owns the name of its cursor, while the command line keeps its own.
    Ok(NgsiV2CursorStore::open_existing(folder, cursor.clone())?)
}

#[cfg(test)]
mod tests {
    use crate::{
        ngsi_v2_cursors::{list_ngsi_v2_cursors, reset_ngsi_v2_cursor, show_ngsi_v2_cursor},
        ngsi_v2_cursors_table::{render_ngsi_v2_cursor, render_ngsi_v2_cursor_list},
        outcome_report::{Outcome, render_outcome},
        test_cursors::{RIVM, cursor, open, refusal},
        test_ngsi_v2_cursors::{DEVICES, ORION, commit_ngsi_v2_cycle, open_ngsi_v2},
    };
    use cassiopeia_ngsi_v2_cursor::cursor_store::NgsiV2CursorStore;
    use cassiopeia_terminal_style::rendering::Rendering;
    use cassiopeia_time_point::time_point::TimePoint;
    use chrono::{TimeDelta, Utc};
    use pretty_assertions::assert_eq;
    use std::{path::Path, time::Duration};
    use tempfile::TempDir;

    /// When E1, the latest entity the cycle of [`madrid_air`] wrote, was modified.
    const E1_MODIFIED: &str = "2026-12-02T09:59:41.512Z";

    /// What every command on the cursor `madrid-air` fails with while a job holds it.
    const IN_USE: &str = "cursor 'madrid-air' is in use by a running job";

    /// The store `madrid-air` of `folder`, of the tenant `smartcity`, after a cycle that wrote E1,
    /// modified at [`E1_MODIFIED`], and E2, modified at 09:58:10.004: its mark is E1's, and the
    /// lookback of one minute keeps E1 alone as seen.
    fn madrid_air(folder: &Path) -> NgsiV2CursorStore {
        let store = open_ngsi_v2(folder, "madrid-air", Some("smartcity"));
        commit_ngsi_v2_cycle(&store, &[("E1", E1_MODIFIED), ("E2", "2026-12-02T09:58:10.004Z")]);
        store
    }

    /// What `show <name>` prints over `folder`.
    fn shown(folder: &Path, name: &str) -> String {
        render_ngsi_v2_cursor(&show_ngsi_v2_cursor(folder, &cursor(name)).unwrap())
    }

    /// What `show madrid-air` prints of the store [`madrid_air`] writes once it holds the mark
    /// `mark` and `seen` seen entities.
    fn madrid_air_shown(mark: &str, seen: usize) -> String {
        format!("api root: {ORION}\ntenant: smartcity\nselection: {DEVICES}\nhigh-water mark: {mark}\nseen: {seen}")
    }

    #[test]
    fn list_prints_the_ngsi_v2_cursors_only() {
        let folder = TempDir::new().unwrap();
        drop(open(folder.path(), "rivm-air", RIVM));
        drop(madrid_air(folder.path()));

        let listed = render_ngsi_v2_cursor_list(&list_ngsi_v2_cursors(folder.path()).unwrap());

        assert_eq!(
            listed,
            [
                "cursor      api root                      tenant     high-water mark           seen",
                "madrid-air  https://orion.example.org/v2  smartcity  2026-12-02T09:59:41.512Z  1",
            ]
            .join("\n")
        );
    }

    #[test]
    fn list_fails_while_a_job_holds_a_cursor() {
        let folder = TempDir::new().unwrap();
        drop(madrid_air(folder.path()));
        let held = open_ngsi_v2(folder.path(), "lisbon-air", None);

        assert_eq!(refusal(list_ngsi_v2_cursors(folder.path())), "cursor 'lisbon-air' is in use by a running job");
        drop(held);
    }

    #[test]
    fn show_prints_the_broker_the_selection_and_the_position() {
        let folder = TempDir::new().unwrap();
        drop(madrid_air(folder.path()));
        drop(open_ngsi_v2(folder.path(), "lisbon-air", None));

        assert_eq!(shown(folder.path(), "madrid-air"), madrid_air_shown(E1_MODIFIED, 1));
        assert_eq!(
            shown(folder.path(), "lisbon-air"),
            format!("api root: {ORION}\ntenant: -\nselection: -\nhigh-water mark: -\nseen: 0")
        );
    }

    #[test]
    fn reset_removes_the_position() {
        let folder = TempDir::new().unwrap();
        drop(madrid_air(folder.path()));

        let store = reset_ngsi_v2_cursor(folder.path(), &cursor("madrid-air"), None).unwrap();

        assert_eq!(store, folder.path().join("madrid-air.redb"));
        assert_eq!(
            render_outcome(&Outcome::CursorReset { store }, Rendering::Plain),
            "madrid-air.redb\nreset \u{b7} cursor store"
        );
        assert_eq!(shown(folder.path(), "madrid-air"), madrid_air_shown("-", 0));
    }

    #[test]
    fn reset_to_an_instant_sets_that_mark_and_clears_what_was_seen() {
        let folder = TempDir::new().unwrap();
        drop(madrid_air(folder.path()));

        reset_ngsi_v2_cursor(folder.path(), &cursor("madrid-air"), Some("2026-12-01T00:00:00Z".parse().unwrap())).unwrap();

        assert_eq!(shown(folder.path(), "madrid-air"), madrid_air_shown("2026-12-01T00:00:00Z", 0));
    }

    #[test]
    fn reset_to_a_duration_sets_the_mark_before_now() {
        let folder = TempDir::new().unwrap();
        drop(madrid_air(folder.path()));
        let six_hours = TimeDelta::hours(6);

        let before = Utc::now();
        reset_ngsi_v2_cursor(folder.path(), &cursor("madrid-air"), Some(TimePoint::Before(Duration::from_hours(6)))).unwrap();
        let after = Utc::now();

        let shown = show_ngsi_v2_cursor(folder.path(), &cursor("madrid-air")).unwrap();
        let position = shown.committed().position().unwrap();
        assert!(after - before < TimeDelta::seconds(1), "the reset took from {before} to {after}");
        assert!(
            before - six_hours <= position.high_water() && position.high_water() <= after - six_hours,
            "{}",
            position.high_water()
        );
        assert!(position.seen().is_empty());
    }

    #[test]
    fn reset_to_an_instant_after_now_is_refused() {
        let folder = TempDir::new().unwrap();
        drop(madrid_air(folder.path()));

        let refused = reset_ngsi_v2_cursor(folder.path(), &cursor("madrid-air"), Some("2126-12-02T10:00:00Z".parse().unwrap()));

        assert_eq!(
            refusal(refused),
            "`--to 2126-12-02T10:00:00Z` is after now, and a cursor reset to it would skip everything before it"
        );
        assert_eq!(shown(folder.path(), "madrid-air"), madrid_air_shown(E1_MODIFIED, 1));
    }

    #[test]
    fn a_cursor_in_use_is_refused() {
        let folder = TempDir::new().unwrap();
        let held = madrid_air(folder.path());

        assert_eq!(refusal(list_ngsi_v2_cursors(folder.path())), IN_USE);
        assert_eq!(refusal(show_ngsi_v2_cursor(folder.path(), &cursor("madrid-air"))), IN_USE);
        assert_eq!(refusal(reset_ngsi_v2_cursor(folder.path(), &cursor("madrid-air"), None)), IN_USE);
        drop(held);
        assert_eq!(shown(folder.path(), "madrid-air"), madrid_air_shown(E1_MODIFIED, 1));
    }

    #[test]
    fn an_absent_cursor_fails_naming_it() {
        let folder = TempDir::new().unwrap();

        assert_eq!(
            refusal(show_ngsi_v2_cursor(folder.path(), &cursor("nope"))),
            format!("cursor 'nope' does not exist in '{}'", folder.path().display())
        );
    }

    #[test]
    fn a_sensorthings_cursor_is_refused_naming_its_kind() {
        let folder = TempDir::new().unwrap();
        drop(open(folder.path(), "rivm-air", RIVM));

        assert_eq!(
            refusal(show_ngsi_v2_cursor(folder.path(), &cursor("rivm-air"))),
            "cursor 'rivm-air' belongs to an input of kind 'sensorthings', not to an NGSI-v2 input"
        );
    }
}
