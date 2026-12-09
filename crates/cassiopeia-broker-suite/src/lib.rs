//! The harness of the NGSI-v2 real-broker suite.
//!
//! The suite loads data into real Orion Context Brokers of every release Cassiopeia reads, runs the
//! `cassiopeia` binary named by `CASSIOPEIA_BIN` against them, and checks what each command writes,
//! prints, sends and keeps. Its scenarios are data, one folder each under `scenarios/`, and its brokers
//! are compose stacks under `stacks/`, one per Orion release, started by hand or by the workflow
//! `broker-suite.yaml`. The test target `scenarios` makes one trial per scenario that applies to the
//! stack `BROKER_SUITE_STACK` names; every trial is ignored unless asked for with `--ignored`, so the
//! workspace's own test run lists them without contacting anything. The trials of a stack whose Orion
//! is older than 2.5.0 run one at a time, since that broker can serve one request's dates to another.
//!
//! The crate depends on no crate of the pipeline: it reads only the binary it runs, the files it
//! writes and what the brokers and the recorder hold.

mod broker_ids;
mod broker_selection;
mod broker_traits;
mod catalogue;
#[cfg(test)]
mod catalogue_check;
#[cfg(test)]
mod catalogue_problem;
mod command;
mod concurrent_steps;
mod dataset;
mod diagnostics;
mod expectation;
mod expectation_check;
mod format_error;
mod generator;
mod harness_error;
mod ld_broker;
mod load;
mod manifest_spec;
mod mismatch;
mod mongo_step;
mod ngsi_entity;
mod normalisation;
mod offset_pages;
mod placeholders;
mod recorder;
mod request_expectation;
mod request_step;
mod requests_check;
mod retry_rule;
mod scenario;
mod scenario_id;
mod scenario_run;
mod service;
mod service_ports;
mod signal;
mod snapshot_check;
mod span;
mod stack;
mod stack_client;
pub mod stack_trials;
mod step;
mod suite_folders;
mod tenant;
pub mod trial;
mod trial_failure;
mod trial_folder;
mod trial_preparation;
mod value_difference;
mod wiremock;
mod written_files;
mod written_folder;
