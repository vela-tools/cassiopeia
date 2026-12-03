//! Collecting a SensorThings API server: the requests of one cycle, followed page by page, written
//! into a snapshot file the profiler and the ingestor read as they would a local one, and the
//! metadata discovery a command reads the same way. Datastreams and the `MultiDatastreams` an input
//! selects, the `HistoricalLocations` of their Things when the input asks for them, and the Things a
//! latest read lists by themselves, are read through the same traversal and paging, under the same
//! limits, with the pacing and the stop check every read made page by page shares. An incremental
//! read resumes from the positions its cursor committed and leaves the update of the cycle for the
//! pipeline to commit, and a run checks once whether its server holds `MultiDatastreams` an input
//! reads none of. A read that asks for features of interest counts the Observations it writes that
//! its server served without one. What a read found that the run carries on past is its findings.

pub mod collection_findings;
pub mod collection_listing;
pub mod collector;
pub mod cursor_cycle;
pub mod cursor_update_slot;
pub mod datastreams_missing;
mod feature_of_interest_check;
pub mod features_of_interest_unserved;
mod historical_location_read;
mod incremental_read;
pub mod metadata_discovery;
pub mod multi_datastreams_unread;
mod observation_budget;
mod observation_read;
mod page_reader;
pub mod range_empty;
mod range_read;
mod snapshot_failure;
mod stream_discovery;
#[cfg(test)]
mod test_collection;
pub mod traversal;
pub mod unread_check;
