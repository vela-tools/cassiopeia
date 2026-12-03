//! The per-stage worker threads the composition root wires together.
//!
//! Each module spawns one stage on its own thread and hands back the policy-controlled channel the next stage
//! reads from, so a run is a chain of threads connected by back-pressured [`Signal`](cassiopeia_common::signal::Signal)
//! channels.

pub(crate) mod aggregator;
pub(crate) mod assembler;
pub(crate) mod batch_sink_report;
pub(crate) mod coded_error;
pub(crate) mod collector;
pub(crate) mod comma_dataset_id_report;
pub(crate) mod discarded_observation_report;
pub(crate) mod dropped_geometry_report;
pub(crate) mod dropped_null_report;
pub(crate) mod duplicate_dataset_id_report;
pub(crate) mod empty_ranges_report;
pub(crate) mod enforcement;
pub(crate) mod entity_template_field;
pub(crate) mod expander;
pub(crate) mod extractor;
pub(crate) mod forwarded;
pub(crate) mod ingestor;
pub(crate) mod ingestor_factories;
pub(crate) mod joined_types_report;
pub(crate) mod limits_reached_report;
pub(crate) mod lost_object_report;
pub(crate) mod merged_records_report;
pub(crate) mod misshapen_rows_report;
pub(crate) mod missing_datastreams_report;
pub(crate) mod nonconformant_types;
pub(crate) mod nonexistent_dates_report;
pub(crate) mod out_of_range_geometry_report;
pub(crate) mod profiler;
pub(crate) mod pump;
pub(crate) mod record_entity;
pub(crate) mod refusal_code;
pub(crate) mod refused_json_payload_report;
pub(crate) mod renamed_columns_report;
pub(crate) mod renamed_readings_report;
pub(crate) mod resolver;
pub(crate) mod skipped_records;
pub(crate) mod snapshot_read_rule;
pub(crate) mod source_warning;
pub(crate) mod stage_env;
pub(crate) mod stream_outcome;
pub(crate) mod transformer;
pub(crate) mod unknown_unit_code_report;
pub(crate) mod unread_multi_datastreams_report;
pub(crate) mod unreadable_expiry_report;
pub(crate) mod unreadable_features_of_interest_report;
pub(crate) mod unreadable_historical_locations_report;
pub(crate) mod unreadable_locations_report;
pub(crate) mod unreadable_multi_results_report;
pub(crate) mod unreadable_observation_report;
pub(crate) mod unreadable_phenomenon_times_report;
pub(crate) mod unreadable_tables_report;
pub(crate) mod unreadable_timestamp_report;
pub(crate) mod unresolved_link_report;
pub(crate) mod unresolved_template_report;
pub(crate) mod unserved_features_of_interest_report;
pub(crate) mod unusable_dataset_id_report;
pub(crate) mod unusable_value_report;
pub(crate) mod validation_abort;
pub(crate) mod validation_decision;
pub(crate) mod validation_report;
pub(crate) mod validator;
pub(crate) mod writer;
