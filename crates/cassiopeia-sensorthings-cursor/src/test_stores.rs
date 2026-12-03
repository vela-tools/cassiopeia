//! What the cursor store's tests share: stores that are no SensorThings store of format 1, as another
//! kind of input or another format records itself.

use cassiopeia_cursor_store::{cursor_kind::CursorKind, store_file::StoreFile};
use std::path::Path;

/// Creates the store `name` in `folder` as a store of `kind`, recording nothing but its kind and
/// format.
pub(crate) fn create_store(folder: &Path, name: &str, kind: &CursorKind) {
    drop(StoreFile::open(folder, name.parse().unwrap(), kind, |_| Ok(())).unwrap());
}
