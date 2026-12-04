//! How an input reads a broker: the `ngsiV2` settings of a manifest input, each with its rules, and
//! the limits that bound one cycle of the read.

pub mod collect_limits;
pub mod entity_limit;
pub mod ngsi_v2_settings;
pub mod page_size;
