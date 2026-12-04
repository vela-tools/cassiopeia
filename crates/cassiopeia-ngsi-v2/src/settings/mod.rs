//! How an input reads a broker: the `ngsiV2` settings of a manifest input, each with its rules, the
//! limits that bound one cycle of the read, and which entities each cycle takes.

pub mod collect_limits;
pub mod entity_limit;
pub mod incremental_read;
pub mod ngsi_v2_settings;
pub mod page_size;
pub mod read_mode;
