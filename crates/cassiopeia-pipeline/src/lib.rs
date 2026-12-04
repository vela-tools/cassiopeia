//! The composition root that wires Cassiopeia's stages into a running pipeline.
//!
//! A [`Pipeline`](pipeline::Pipeline) is built from a manifest and an engine
//! [`PipelineConfig`](pipeline_config::PipelineConfig), then executed with
//! [`Pipeline::run`](pipeline::Pipeline::run). Each stage runs on its own thread, connected to the
//! next by a policy-controlled [`Signal`](cassiopeia_common::signal::Signal) channel, so the whole pipeline is
//! a back-pressured chain from collector to writer. A [`Schedule`](cassiopeia_manifest::schedule::Schedule)
//! decides how often the chain repeats, and a [`RunController`](controller::RunController) lets an
//! external signal cancel it mid-run.

mod attempt_scratch;
mod completion;
mod context_resolution;
pub mod controller;
mod cursor_stores;
mod cycle;
mod cycle_outcome;
#[cfg(test)]
mod end_to_end;
pub mod error;
mod factories;
mod failure_code;
mod first_cycle;
mod format_deprecation_report;
mod held_store;
mod input_config;
mod kind_stores;
mod lane_failure;
pub mod local_context_error;
mod mapping_finding_report;
mod mapping_loading;
mod memory_sampler;
mod ngsi_v2_held_store;
pub mod observer;
mod phase1;
mod phase2;
pub mod pipeline;
pub mod pipeline_config;
pub mod pipeline_stage;
mod run_compatibility;
mod schedule_driver;
mod scheduled_run;
mod schema_resolution;
mod sensorthings_held_store;
mod stages;
pub mod state_read;

#[cfg(test)]
mod test_engine;
#[cfg(test)]
mod test_reporter;
