//! What every cursor store shares, whatever the input whose read positions it keeps.
//!
//! An incremental read resumes where the last successful cycle stopped, so it keeps its position
//! across runs in a cursor store: one redb database per cursor, `<cursors folder>/<cursor>.redb`. An
//! open store holds its file exclusively, against every other open in this process and in any other,
//! so two runs never advance one cursor. Each store records the kind of input it belongs to and the
//! format that kind stores it in, and is opened only as a store of that kind and format.
//!
//! This crate knows no input. A kind of input states its kind, its format and how a message names
//! one of its inputs; it writes what else its store records, and its own tables, in the transaction
//! that creates the store, and reads and changes those tables itself. Every kind keeps the entities
//! its position has seen in the same way, each by the key its kind identifies an entity by, and is
//! reset to the same targets.

pub mod cursor_kind;
pub mod cursor_name;
pub mod cursors_folder;
pub mod reset_target;
pub mod seen_entities;
pub mod store_error;
pub mod store_file;
pub mod store_metadata;
