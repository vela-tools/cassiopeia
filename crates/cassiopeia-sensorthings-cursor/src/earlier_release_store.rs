//! A cursor store that Cassiopeia 1.3.1 wrote, kept as it wrote it, which this version opens, lists,
//! shows, resets and commits to as that release did: the store format has not changed since.
//!
//! The store is the cursor `rivm-air` of an input reading `https://api-samenmeten.rivm.nl/v1.0`,
//! after two cycles with a lookback of one hour. The cycle that started at 10:00 on 2026-11-12 wrote
//! the Observations 50 at 09:30 and 51 at 09:50 of the Datastream 5, the Observation `o-1` at 09:45
//! of the Datastream `t-9`, the Observation 41 at 09:40 of the `MultiDatastream` 4 and the
//! `HistoricalLocation` 88 at 09:04 of the Thing 12512. The cycle that started at 11:00 wrote the
//! Observation 52 at 10:40 of the Datastream 5, and listed the `MultiDatastream` 4 and the Thing
//! 12512 without writing for them, but not the Datastream `t-9`.

use crate::{
    cursor_store::CursorStore,
    cursor_store_error::CursorStoreError,
    cursor_update::CursorUpdate,
    positions::Positions,
    reset::{IdText, ResetScope},
};
use cassiopeia_cursor_store::{cursor_name::CursorName, reset_target::ResetTarget, seen_entities::SeenEntities};
use cassiopeia_sensorthings::{entity_id::EntityId, read_stream::ReadStream, service_root::ServiceRoot, stream_id::StreamId};
use chrono::{DateTime, Utc};
use pretty_assertions::assert_eq;
use std::{collections::BTreeMap, fs, time::Duration};
use tempfile::TempDir;

/// The store as Cassiopeia 1.3.1 wrote it.
const WRITTEN_BY_1_3_1: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/v1.3.1/rivm-air.redb");

/// The server the store's positions were read from.
const RIVM: &str = "https://api-samenmeten.rivm.nl/v1.0";

/// The high-water mark, the entities seen, the start of the last cycle that listed the stream and the
/// start of the first cycle that no longer listed it, of a position.
type Held = (DateTime<Utc>, SeenEntities<EntityId>, DateTime<Utc>, Option<DateTime<Utc>>);

/// A cursors folder holding a copy of the store, so a test that changes it leaves the fixture as it
/// was.
fn folder() -> TempDir {
    let folder = TempDir::new().unwrap();
    fs::copy(WRITTEN_BY_1_3_1, folder.path().join("rivm-air.redb")).unwrap();
    folder
}

fn cursor() -> CursorName {
    "rivm-air".parse().unwrap()
}

fn root(text: &str) -> ServiceRoot {
    text.parse().unwrap()
}

/// The instant `time` on 2026-11-12, in UTC.
fn at(time: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&format!("2026-11-12T{time}:00Z")).unwrap().to_utc()
}

/// The entities `entities`, each with the time it was written for.
fn seen(entities: &[(EntityId, &str)]) -> SeenEntities<EntityId> {
    SeenEntities::from(entities.iter().map(|(id, time)| (id.clone(), at(time))).collect::<BTreeMap<_, _>>())
}

fn datastream(id: EntityId) -> ReadStream {
    ReadStream::Data(StreamId::Datastream(id))
}

fn multi_datastream(id: i64) -> ReadStream {
    ReadStream::Data(StreamId::MultiDatastream(EntityId::Integer(id)))
}

fn thing(id: i64) -> ReadStream {
    ReadStream::Thing(EntityId::Integer(id))
}

fn text(id: &str) -> EntityId {
    EntityId::Text(id.into())
}

/// Every position of `positions`, by stream, in the order the store keeps them.
fn held(positions: &Positions) -> Vec<(ReadStream, Held)> {
    positions
        .iter()
        .map(|(stream, position)| {
            (
                stream.clone(),
                (position.high_water(), position.seen().clone(), position.last_listed(), position.missing_since()),
            )
        })
        .collect()
}

/// The positions the store holds as Cassiopeia 1.3.1 wrote it.
fn as_written() -> Vec<(ReadStream, Held)> {
    vec![
        (
            datastream(EntityId::Integer(5)),
            (
                at("10:40"),
                seen(&[(EntityId::Integer(51), "09:50"), (EntityId::Integer(52), "10:40")]),
                at("11:00"),
                None,
            ),
        ),
        (
            datastream(text("t-9")),
            (at("09:45"), seen(&[(text("o-1"), "09:45")]), at("10:00"), Some(at("11:00"))),
        ),
        (multi_datastream(4), (at("09:40"), seen(&[(EntityId::Integer(41), "09:40")]), at("11:00"), None)),
        (thing(12512), (at("09:04"), seen(&[(EntityId::Integer(88), "09:04")]), at("11:00"), None)),
    ]
}

/// The message `outcome` failed with.
fn refusal<T>(outcome: Result<T, CursorStoreError>) -> String {
    outcome.err().map(|error| error.to_string()).unwrap_or_default()
}

#[test]
fn a_store_written_by_1_3_1_opens_and_shows_its_positions() {
    let folder = folder();

    let opened = CursorStore::open(folder.path(), cursor(), root(RIVM)).unwrap();
    assert_eq!(held(&opened.positions().unwrap()), as_written());
    drop(opened);
    let inspected = CursorStore::open_existing(folder.path(), cursor()).unwrap();

    assert_eq!(inspected.service_root(), &root(RIVM));
    assert_eq!(inspected.path(), folder.path().join("rivm-air.redb"));
    assert_eq!(held(&inspected.positions().unwrap()), as_written());
}

#[test]
fn a_store_written_by_1_3_1_is_listed() {
    let folder = folder();

    let listed = CursorStore::list(folder.path())
        .unwrap()
        .map(|store| store.map(|store| (store.cursor().to_string(), store.service_root().to_string())))
        .collect::<Result<Vec<_>, _>>()
        .unwrap();

    assert_eq!(listed, [("rivm-air".to_owned(), RIVM.to_owned())]);
}

#[test]
fn a_store_written_by_1_3_1_is_refused_with_the_same_messages() {
    let folder = folder();

    assert_eq!(
        refusal(CursorStore::open(folder.path(), cursor(), root("https://iot.example.org/v1.1"))),
        format!(
            "cursor 'rivm-air' keeps the read positions of '{RIVM}', not of 'https://iot.example.org/v1.1': name another cursor for 'https://iot.example.org/v1.1'"
        )
    );
    let held_open = CursorStore::open(folder.path(), cursor(), root(RIVM)).unwrap();
    assert_eq!(
        refusal(held_open.reset(&ResetScope::Datastream(IdText::from("42".to_owned())), ResetTarget::InitialPoint)),
        "cursor 'rivm-air' holds no position for the Datastream '42'"
    );
    assert_eq!(
        refusal(CursorStore::open(folder.path(), cursor(), root(RIVM))),
        "cursor 'rivm-air' is in use by a running job"
    );
    assert_eq!(
        refusal(CursorStore::open_existing(folder.path(), cursor())),
        "cursor 'rivm-air' is in use by a running job"
    );
    assert_eq!(
        refusal(CursorStore::list(folder.path()).unwrap().collect::<Result<Vec<_>, _>>()),
        "cursor 'rivm-air' is in use by a running job"
    );
    drop(held_open);
}

#[test]
fn a_store_written_by_1_3_1_is_reset() {
    let folder = folder();
    let store = CursorStore::open_existing(folder.path(), cursor()).unwrap();

    store
        .reset(&ResetScope::Datastream(IdText::from("5".to_owned())), ResetTarget::HighWater(at("08:00")))
        .unwrap();
    store
        .reset(&ResetScope::Thing(IdText::from("12512".to_owned())), ResetTarget::InitialPoint)
        .unwrap();
    let rewound = held(&store.positions().unwrap());
    store.reset(&ResetScope::Store, ResetTarget::InitialPoint).unwrap();

    assert_eq!(
        rewound,
        [
            (datastream(EntityId::Integer(5)), (at("08:00"), SeenEntities::default(), at("11:00"), None)),
            (
                datastream(text("t-9")),
                (at("09:45"), seen(&[(text("o-1"), "09:45")]), at("10:00"), Some(at("11:00"))),
            ),
            (multi_datastream(4), (at("09:40"), seen(&[(EntityId::Integer(41), "09:40")]), at("11:00"), None),),
        ]
    );
    assert_eq!(store.positions().unwrap(), Positions::default());
}

#[test]
fn a_store_written_by_1_3_1_is_committed_to() {
    let folder = folder();
    let store = CursorStore::open(folder.path(), cursor(), root(RIVM)).unwrap();
    let mut update = CursorUpdate::new(at("12:00"), Duration::from_hours(1));
    update.record(datastream(EntityId::Integer(5)), seen(&[(EntityId::Integer(53), "11:30")]));
    update.record(datastream(text("t-9")), seen(&[(text("o-2"), "11:20")]));
    update.record(multi_datastream(4), SeenEntities::default());
    update.record(thing(12512), SeenEntities::default());

    store.commit(update).unwrap();
    drop(store);
    let reopened = CursorStore::open(folder.path(), cursor(), root(RIVM)).unwrap();

    assert_eq!(
        held(&reopened.positions().unwrap()),
        [
            (
                datastream(EntityId::Integer(5)),
                (
                    at("11:30"),
                    seen(&[(EntityId::Integer(52), "10:40"), (EntityId::Integer(53), "11:30")]),
                    at("12:00"),
                    None,
                ),
            ),
            (datastream(text("t-9")), (at("11:20"), seen(&[(text("o-2"), "11:20")]), at("12:00"), None)),
            (multi_datastream(4), (at("09:40"), seen(&[(EntityId::Integer(41), "09:40")]), at("12:00"), None),),
            (thing(12512), (at("09:04"), seen(&[(EntityId::Integer(88), "09:04")]), at("12:00"), None)),
        ]
    );
}
