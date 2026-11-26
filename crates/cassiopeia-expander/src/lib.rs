//! Expansion stage of the Cassiopeia pipeline.
//!
//! The expander takes raw [`Record`](cassiopeia_ir::record::Record)s and, guided by a compiled
//! mapping, produces one [`Fragment`](cassiopeia_ir::fragment::Fragment) per entity every entity
//! template of the mapping produces: the partial NGSI-LD entities the later stages resolve,
//! validate, and write. Each entity's identifier and the objects of its relationships are rendered
//! from their URI templates here, its scope resolved, and its `expiresAt`.
//!
//! Each entity a record describes stands on its own: a failure in an entity's own identifier,
//! scope, or `expiresAt` keeps that entity from being written, since there is no entity without
//! them, and costs no other entity of the record. A relationship links only entities that are
//! written. A relationship whose object template fails to render costs the entity that link, not
//! the entity itself: the loss is recorded in
//! [`ExpansionLosses`](crate::expansion_losses::ExpansionLosses), beside an entity `expiresAt` that
//! reads as no instant, and the entity is still expanded. An object that renders as no URI, or
//! into which a value that is no text is inserted, costs only that object, and is recorded there
//! too.

mod entity_head;
#[cfg(test)]
mod entity_links;
pub mod error;
pub mod expander;
#[cfg(test)]
mod expander_fixture;
pub mod expansion_losses;
mod expiry_resolution;
pub mod generic;
pub mod id_error;
mod identifier;
mod item_tokens;
pub mod lost_object;
pub mod lost_objects;
mod record_expansion;
mod relationship_objects;
pub mod router;
pub mod scope_error;
mod scope_resolution;
