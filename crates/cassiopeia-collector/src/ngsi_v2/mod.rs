//! Collecting an NGSI-v2 broker: the entities the input's selection asks for in its tenant, read
//! page by page into a snapshot file the profiler and the ingestor read as they would a local one. A
//! current read takes every selected entity, seeking by creation time; an incremental read takes
//! those modified since the position its cursor committed, seeking by modification time, drops what
//! the position has seen unchanged, and leaves the position's update for the run to commit, starting
//! again when the selection its cursor recorded differs. A read shares the pacing and the stop check
//! of every read made page by page, sends the tenant of its settings and the service paths of its
//! selection with each request, and counts the entities it wrote without a time to seek from, and
//! those a read of several service paths wrote without their path. A broker older than Orion 3.1.0,
//! which does not know `options=skipForwarding`, is read without the option only while it holds no
//! registration of a context provider, as it is asked before the read's first page and after its
//! last. A read stops at the first of its limits it meets, on the pages it reads and the entities it
//! writes, and keeps what it wrote. What a read found that the run carries on past is its findings.
//! The entity types a broker holds are listed, and a few entities of each sampled by the first page
//! of a read of it alone, for a command, with the pacing, the headers and the stop check of a read,
//! and by no run.

#[cfg(test)]
mod bounded_reads;
pub mod broker_requests;
pub mod collection_findings;
pub mod collector;
pub mod cursor_selection_changed;
pub mod entities_undated;
mod entity_sink;
mod forwarding_negotiation;
mod incremental_read;
#[cfg(test)]
mod incremental_reads;
#[cfg(test)]
mod older_broker_reads;
mod page_read;
mod position_record;
mod read_bounds;
mod registrations_check;
mod remembered_entities;
mod seek_traversal;
pub mod service_paths_unreported;
mod tenancy_headers;
#[cfg(test)]
mod test_collection;
pub mod type_samples;
pub mod types_listing;
mod undated_count;
mod unreported_path_count;
