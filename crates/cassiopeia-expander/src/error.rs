use crate::{id_error::IdError, scope_error::ScopeError};
use cassiopeia_common::collection::CollectionName;
use cassiopeia_mapping::template::error::TemplateError;
use thiserror::Error;

/// Why an entity a record describes is not written, or why the record describes none.
#[derive(Debug, Error)]
pub enum ExpanderError {
    /// The entity's identifier, or the object of one of its relationships, gives no identifier.
    #[error(transparent)]
    Id(#[from] IdError),

    /// The entity's scope could not be generated.
    #[error(transparent)]
    Scope(#[from] ScopeError),

    /// The entity's `expiresAt` template failed to resolve against the record. The template's own
    /// error names its declaration and mapping document, so it is the whole message.
    #[error(transparent)]
    Expiry(#[from] TemplateError),

    /// An entity template's `each` failed to render for the record, so the record produces no entity
    /// of that template. The template's own error names its entity template and mapping document,
    /// so it is the whole message.
    #[error(transparent)]
    Each(TemplateError),

    /// A record's collection label matched no mapping in a `Collections` binding.
    #[error("No mapping is bound to the source collection '{0}'")]
    UnmatchedCollection(CollectionName),

    /// A `Collections` binding requires a collection label, but the record carried none.
    #[error("A record without a source collection cannot be routed under a 'mappings' binding")]
    CollectionMissing,
}
