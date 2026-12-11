//! Collection stage for the Cassiopeia pipeline.
//!
//! The collector is the transport head of the pipeline: it resolves each configured
//! [`Input`](cassiopeia_common::input::Input) to a local file (using a local path in place,
//! downloading a remote URL into the scratch folder of the cycle's attempt, or reading a SensorThings
//! API server or an NGSI-v2 broker into a snapshot file there) and emits one
//! [`CollectedPayload`](cassiopeia_ir::payload::CollectedPayload) per source for the profiler to
//! read. It returns what the collector that ran found and did not fail on, for the run to report.
//! No response body is read past the most its input may read, counted as the server sent it.
//!
//! A read made page by page shares the pacing between its requests, the check that ends it when
//! the run is stopped, the count of the items a cycle writes up to their limit, and the finding that
//! a collection limit stopped it, whatever server it reads.
//! An incremental read, of whatever kind, resumes from the position its cursor committed and leaves
//! its update in a slot of the update's own type, for the pipeline to commit.

mod body_read;
pub mod collection_end;
pub mod collection_findings;
pub mod collector;
pub mod cursor_cycle;
pub mod cursor_update_slot;
mod cycle_budget;
pub mod downloaded_file;
pub mod downloader;
pub mod error;
pub mod fetched_body;
pub mod file_extension;
pub mod generic;
pub mod limit_reached;
pub mod ngsi_v2;
pub mod oversize;
mod paced_requests;
#[cfg(test)]
mod recording_server;
pub mod redirect;
mod request_pacing;
pub mod scratch_files;
pub mod sensorthings;
mod snapshot_failure;
pub mod source;
mod stop_check;
#[cfg(test)]
mod test_collection;
