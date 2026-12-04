use crate::{cursor_store_error::NgsiV2CursorError, position::Position};
use cassiopeia_cursor_store::{cursor_name::CursorName, seen_entities::SeenEntities, store_error::StoreError};
use cassiopeia_ngsi_v2::entity::entity_key::EntityKey;
use chrono::{DateTime, Utc};
use redb::{ReadableTable, TableDefinition, WriteTransaction};
use std::collections::BTreeMap;
use strum::IntoStaticStr;

/// The table of a store's position: its one key, [`PositionKey::HighWater`], maps to the high-water
/// mark, encoded as `MessagePack`. A store without it has no position.
pub(crate) const POSITION: TableDefinition<&str, &[u8]> = TableDefinition::new("position");

/// The table of the entities a store's position has seen: each entity's key, encoded as
/// `MessagePack`, maps to the modification time it was written with, encoded the same way.
pub(crate) const SEEN: TableDefinition<&[u8], &[u8]> = TableDefinition::new("seen");

/// The keys of the position table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
enum PositionKey {
    /// The high-water mark.
    HighWater,
}

/// The position the tables `position` and `seen` of the store of the cursor `cursor` hold, or
/// `None` when they hold none, read in whichever transaction opened them.
///
/// # Errors
///
/// Returns [`NgsiV2CursorError::UnreadablePosition`] when the mark, a key or a time cannot be
/// decoded, and [`NgsiV2CursorError::Store`] with [`StoreError::Storage`] when a table cannot be
/// read.
pub(crate) fn read_position(
    position: &impl ReadableTable<&'static str, &'static [u8]>,
    seen: &impl ReadableTable<&'static [u8], &'static [u8]>,
    cursor: &CursorName,
) -> Result<Option<Position>, NgsiV2CursorError> {
    let unreadable = |source| NgsiV2CursorError::UnreadablePosition {
        // Each error owns the name of the cursor it names, and outlives the store.
        cursor: cursor.clone(),
        source,
    };
    let Some(mark) = position.get(<&str>::from(PositionKey::HighWater)).map_err(StoreError::storage(cursor))? else {
        return Ok(None);
    };
    let high_water: DateTime<Utc> = rmp_serde::from_slice(mark.value()).map_err(unreadable)?;
    let seen = seen
        .iter()
        .map_err(StoreError::storage(cursor))?
        .map(|entry| {
            let (key, time) = entry.map_err(StoreError::storage(cursor))?;
            let key: EntityKey = rmp_serde::from_slice(key.value()).map_err(unreadable)?;
            let time: DateTime<Utc> = rmp_serde::from_slice(time.value()).map_err(unreadable)?;
            Ok((key, time))
        })
        .collect::<Result<BTreeMap<_, _>, NgsiV2CursorError>>()?;
    Ok(Some(Position::new(high_water, SeenEntities::from(seen))))
}

/// Replaces the position the store of the cursor `cursor` holds with `position`, or with none, in
/// `transaction`.
///
/// # Errors
///
/// Returns [`NgsiV2CursorError::UnwritablePosition`] when the mark, a key or a time cannot be
/// encoded, and [`NgsiV2CursorError::Store`] with [`StoreError::Storage`] when a table cannot be
/// written.
pub(crate) fn write_position(transaction: &WriteTransaction, position: Option<&Position>, cursor: &CursorName) -> Result<(), NgsiV2CursorError> {
    let unwritable = |source| NgsiV2CursorError::UnwritablePosition {
        // Each error owns the name of the cursor it names, and outlives the store.
        cursor: cursor.clone(),
        source,
    };
    let mut mark = transaction.open_table(POSITION).map_err(StoreError::storage(cursor))?;
    let mut seen = transaction.open_table(SEEN).map_err(StoreError::storage(cursor))?;
    mark.retain(|_, _| false).map_err(StoreError::storage(cursor))?;
    seen.retain(|_, _| false).map_err(StoreError::storage(cursor))?;
    let Some(position) = position else {
        return Ok(());
    };
    let high_water = rmp_serde::to_vec(&position.high_water()).map_err(unwritable)?;
    mark.insert(<&str>::from(PositionKey::HighWater), high_water.as_slice())
        .map_err(StoreError::storage(cursor))?;
    for (key, time) in position.seen().iter() {
        let key = rmp_serde::to_vec(key).map_err(unwritable)?;
        let time = rmp_serde::to_vec(&time).map_err(unwritable)?;
        seen.insert(key.as_slice(), time.as_slice()).map_err(StoreError::storage(cursor))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{
        position::Position,
        position_tables::{POSITION, PositionKey, SEEN, read_position, write_position},
        test_cursor::{at, key},
    };
    use cassiopeia_cursor_store::{cursor_name::CursorName, seen_entities::SeenEntities};
    use pretty_assertions::assert_eq;
    use redb::{Database, ReadableDatabase};

    #[test]
    fn the_position_key_is_written_in_kebab_case() {
        assert_eq!(<&str>::from(PositionKey::HighWater), "high-water");
    }

    #[test]
    fn a_position_is_read_back_as_it_was_written_and_none_as_none() {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::create(folder.path().join("position.redb")).unwrap();
        let cursor = CursorName::try_from("madrid-air".to_owned()).unwrap();
        let mut seen = SeenEntities::default();
        seen.insert(key("d-17", Some("/Madrid/Devices")), at("09:59:41.512"));
        seen.insert(key("d-17", None), at("09:59:41.512"));
        let position = Position::new(at("09:59:41.512"), seen);

        for written in [Some(&position), None] {
            let transaction = database.begin_write().unwrap();
            write_position(&transaction, written, &cursor).unwrap();
            transaction.commit().unwrap();

            let transaction = database.begin_read().unwrap();
            let read = read_position(&transaction.open_table(POSITION).unwrap(), &transaction.open_table(SEEN).unwrap(), &cursor).unwrap();

            assert_eq!(read.as_ref(), written);
        }
    }
}
