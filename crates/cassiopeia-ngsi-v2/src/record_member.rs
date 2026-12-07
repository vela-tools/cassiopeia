//! The names of the members of the record one entity a broker served gives, which a mapping's
//! templates read.

/// The member a record holds the broker the entity was read from in: its API root, host and tenant.
pub const BROKER_MEMBER: &str = "broker";

/// The member a record holds the entity's own members in: its `id`, its `type` and the values of its
/// builtin attributes.
pub const ENTITY_MEMBER: &str = "entity";

/// The member a record holds the entity's attributes in, each under its name as served.
pub const ATTRIBUTES_MEMBER: &str = "attributes";

/// The member an attribute of a location type holds its value in as a `GeoJSON` geometry, in the
/// record, when the value gives one.
pub const GEOMETRY_MEMBER: &str = "geometry";
