//! Mapping format v4 for Cassiopeia.
//!
//! A v4 document is read into its own types, checked as v4 checks it, and lowered into the mapping
//! model every pipeline stage runs (see [`read::read`]). Nothing outside this crate reads a v4 type,
//! except the mapping wizard, which still builds v4 documents. A v4 document is migrated to mapping
//! format v5 through the same lowering (see [`migration::migrate::migrate`]).
//!
//! Exists for mapping format v4 only, and is removed with it.

pub mod attribute;
pub mod conversion;
pub mod conversion_refusal;
pub mod conversion_resolution;
pub mod document_key;
pub mod entity_members;
mod finding;
pub mod identity;
pub mod ignored_key;
mod ignored_keys;
pub mod instance_placement;
mod lowering;
pub mod mapping;
pub mod migration;
pub mod read;
mod reserved_names;
pub mod scope;
pub mod synthetic_entity;
pub mod target;
mod transformation_reading;
mod unread_keys;
pub mod value_type_placement;
pub mod version;
