//! The keys of an entity template that are no attribute of it, and the attributes ETSI GS CIM 009
//! v1.9.1 types for it.

/// The members of an entity template that are not attributes, which v5 reads before any attribute:
/// the entity's `id`, `type`, `scope` and `expiresAt`, and the template's own `each` and
/// `dataModel` directives.
pub const ENTITY_MEMBERS: [&str; 6] = ["each", "id", "type", "dataModel", "scope", "expiresAt"];

/// The attributes ETSI GS CIM 009 v1.9.1 Table 5.2.4-1 names for an entity, each a `GeoProperty`.
pub const GEO_PROPERTIES: [&str; 3] = ["location", "observationSpace", "operationSpace"];
