//! The migration of a v4 mapping to mapping format v5 (see [`migrate::migrate`]): the document is
//! lowered as a v4 run lowers it, every construct that exists for v4 only is converted into the
//! constructs of v5, and the result is printed and read back.
//!
//! Exists for mapping format v4 only, and is removed with it.

mod concatenation_guard;
mod declaration_migration;
mod declared_transformation;
mod document_migration;
mod entity_migration;
mod identifier_migration;
mod json5_comments;
mod language_migration;
mod member_migration;
pub mod migrate;
pub mod migrated_mapping;
pub mod migration_error;
pub mod migration_finding;
mod migration_log;
pub mod migration_style;
mod qualifier_migration;
mod reading_migration;
mod template_migration;
mod value_migration;
mod vocab_migration;
