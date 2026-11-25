//! The lowering of a checked v4 document into the mapping model every pipeline stage runs.
//!
//! The lowering reproduces v4 exactly: every behaviour v4 has that the model has no general
//! feature for is expressed through a variant that exists for mapping format v4 only, and every
//! construct the specification defines nowhere is dropped with a warning.

pub(crate) mod declaration_lowering;
pub(crate) mod document_lowering;
#[cfg(test)]
mod lowering_fixture;
pub(crate) mod properties_lowering;
pub(crate) mod uri_lowering;
pub(crate) mod value_lowering;
