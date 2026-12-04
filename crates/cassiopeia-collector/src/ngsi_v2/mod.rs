//! Collecting an NGSI-v2 broker: every entity the input's selection asks for in its tenant, read
//! page by page, seeking by creation time, into a snapshot file the profiler and the ingestor read as
//! they would a local one. A read shares the pacing and the stop check of every read made page by
//! page, sends the tenant of its settings and the service paths of its selection with each request,
//! and counts the entities it wrote without a creation time to seek from, and those a read of several
//! service paths wrote without their path. A broker older than Orion 3.1.0, which does not know
//! `options=skipForwarding`, is read without the option only while it holds no registration of a
//! context provider, as it is asked before the read's first page and after its last. What a read
//! found that the run carries on past is its findings.

pub mod collection_findings;
pub mod collector;
pub mod entities_undated;
mod forwarding_negotiation;
#[cfg(test)]
mod older_broker_reads;
mod page_read;
mod registrations_check;
mod remembered_entities;
mod seek_traversal;
pub mod service_paths_unreported;
mod tenancy_headers;
#[cfg(test)]
mod test_collection;
mod undated_count;
mod unreported_path_count;
