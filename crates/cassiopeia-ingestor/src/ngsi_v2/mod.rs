//! Reading an NGSI-v2 snapshot file into records.
//!
//! A snapshot holds one entity per line, as the broker served it. Each entity gives one record, which
//! holds the `broker` the entity was read from, the `entity`'s own members, and its `attributes`, so
//! no attribute name can shadow a member of the entity. A record's collection is its entity type,
//! so a `mappings` list routes each type to the mapping written for it.

mod attribute_member;
mod broker_member;
mod coordinate_text;
#[cfg(test)]
mod entity_fixture;
mod entity_member;
pub mod error;
pub mod ingest_losses;
pub mod ingestor;
mod location_reading;
mod record_builder;
