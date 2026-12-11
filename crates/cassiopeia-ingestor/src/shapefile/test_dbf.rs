//! Changing a `.dbf` the tests wrote, in ways the `dbase` writer offers no call for.

use std::{fs, path::Path};

/// The deletion flag of a record marked deleted, the byte that opens the record.
const DELETED: u8 = b'*';

/// Marks record `index` of the `.dbf` at `dbf_path` deleted, as dBase does before a table is packed:
/// the record keeps its place and its fields, and only its deletion flag changes.
pub(crate) fn mark_record_deleted(dbf_path: &Path, index: usize) {
    let mut bytes = fs::read(dbf_path).unwrap();
    // The header stores where the first record starts and how long every record is, both as
    // little-endian 16-bit numbers, at offsets 8 and 10.
    let first_record = usize::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    let record_length = usize::from(u16::from_le_bytes([bytes[10], bytes[11]]));
    bytes[first_record + index * record_length] = DELETED;
    fs::write(dbf_path, bytes).unwrap();
}
