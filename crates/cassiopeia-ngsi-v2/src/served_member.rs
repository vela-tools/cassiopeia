//! The names of the members a broker writes an entity and its attributes with.

/// The member an entity is identified by within its type.
pub const ID_MEMBER: &str = "id";

/// The member an entity names its type by, and an attribute its type.
pub const TYPE_MEMBER: &str = "type";

/// The member an attribute holds its value in.
pub const VALUE_MEMBER: &str = "value";

/// The member an attribute holds its metadata in.
pub const METADATA_MEMBER: &str = "metadata";
