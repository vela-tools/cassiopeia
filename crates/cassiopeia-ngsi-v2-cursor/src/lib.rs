//! The cursor store of incremental NGSI-v2 reads.
//!
//! An incremental read asks a broker only for the entities modified since the last successful
//! cycle, so it keeps one read position across runs: the latest modification time written, the
//! entities written within the lookback behind it, and the selection the position was read with,
//! since a position is true only for what was asked for. A broker stamps a change before it stores
//! it, so the next read starts a lookback behind the mark and drops an entity it has seen at the
//! same modification time.
//!
//! Each cursor is a cursor store of the kind `ngsi-v2`, whose file, lock, kind and format the shared
//! cursor store keeps, and which records beside them the API root and the tenant its position was
//! read from. What a cycle read forms an update, a value that changes nothing until it is committed
//! in one write transaction, so a cycle that fails leaves its cursor where it was. The store neither
//! reads a broker nor judges a selection: the collector compares the selection it reads with the one
//! the store recorded, and the pipeline commits what the collector read. The command line lists the
//! stores of a cursors folder, shows what each holds and resets its position.

pub mod broker_tenant;
pub mod committed_cursor;
pub mod cursor_store;
pub mod cursor_store_error;
pub mod cursor_update;
pub mod position;
mod position_tables;
mod reset;
mod store_metadata;
#[cfg(test)]
mod test_cursor;
