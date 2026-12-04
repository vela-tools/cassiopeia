//! The NGSI-v2 vocabulary Cassiopeia shares across its stages.
//!
//! An NGSI-v2 input crosses several stages: whatever reads a broker writes a snapshot, the profiler
//! recognizes it, and the ingestor turns it into records. Each of them speaks of the same things, so
//! they live here, free of I/O beyond the reader and writer handed to the snapshot file: the API
//! root a broker is addressed under, the name of an entity's attribute, the tenant and the service
//! paths a read names, and the snapshot file that is the boundary between transport and format.

pub mod api_root;
pub mod attribute_name;
pub mod snapshot;
pub mod tenancy;
