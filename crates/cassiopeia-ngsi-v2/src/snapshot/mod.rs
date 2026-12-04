//! The snapshot file: what a read of an NGSI-v2 broker collected, as UTF-8 JSON Lines.
//!
//! Line 1 is the [`header::SnapshotHeader`]. Every further line is one entity, in the order the read
//! served it, as `{"entity": {...}}`. Everything under `entity` is the broker's JSON as served; the
//! rest is Cassiopeia's own format, with camelCase keys and kebab-case values. A snapshot holds no
//! request header and no credential.

pub mod entity_line;
pub mod error;
pub mod header;
pub mod read_kind;
pub mod reader;
pub mod writer;
