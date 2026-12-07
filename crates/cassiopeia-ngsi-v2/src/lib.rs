//! The NGSI-v2 vocabulary Cassiopeia shares across its stages.
//!
//! An NGSI-v2 input crosses several stages: the collector reads a broker into a snapshot, the
//! profiler recognizes it, and the ingestor turns it into records. Each of them speaks of the same
//! things, so they live here, free of transport and of I/O beyond the reader and writer handed to
//! the snapshot file: the API root a broker is addressed under and the settings it is read with,
//! which entities each cycle takes and the range of modification times an incremental read asks
//! for, the tenant and the service paths a read names and the headers that name them, the entity
//! types, the id pattern and the query expression it selects, the selection they form and the
//! canonical text a cursor records of it, what identifies an entity and the builtin attributes a
//! broker serves it with, the members of an entity read as attributes and of the record it gives, the name of an attribute and
//! of its metadata, the type a broker serves it with and the types it holds a location under, the requests a read sends, by the key it orders and seeks by, and how
//! they are encoded, whether a read keeps to the broker's own entities with an option or because
//! the broker holds no registration, the pages and the registrations a broker answers with and the
//! rule for what follows each page, the entity types a broker lists with the types of their
//! attributes, and the snapshot file that is the boundary between transport and format.

pub mod api_root;
pub mod attribute_name;
pub mod attribute_type;
pub mod broker;
pub mod entity;
mod first_repeat;
mod json_array;
pub mod json_kind;
pub mod location_type;
pub mod metadata_name;
pub mod paging;
pub mod record_member;
pub mod request;
pub mod selection;
pub mod served_member;
pub mod settings;
pub mod snapshot;
pub mod tenancy;
#[cfg(test)]
mod test_times;
pub mod types_listing;
