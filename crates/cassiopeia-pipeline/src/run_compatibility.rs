use crate::{
    error::{PipelineError, Result},
    input_config::{InputConfig, LaneSource},
    state_read::StateRead,
};
use cassiopeia_common::broker_operation::BrokerOperationKind;
use cassiopeia_manifest::{
    output::{destination::Destination, temporal::TemporalRepresentation},
    schedule::Schedule,
};
use cassiopeia_ngsi_v2::snapshot::read_kind::ReadKind;
use cassiopeia_sensorthings::{read_kind::SnapshotRecords, service::SensorThingsService, settings::read_mode::ReadMode};
use url::Url;

/// Refuses a run whose inputs, destination, temporal output and schedule contradict each other,
/// when the run is built and before anything is read.
///
/// - A series run against a Context Broker needs `operation: "temporal"`: a folded `EntityTemporal`
///   only belongs at the broker's `/temporal/entities` endpoint (ETSI GS CIM 009 v1.9.1 clause
///   5.6.11).
/// - A SensorThings read that gives one record per Observation, as a range or an incremental read
///   does, needs series output. A current-state store keeps one record per entity and mapping, the one with the latest
///   `observedAt` (clause 4.8), so it would keep one reading of each Thing and discard the rest.
/// - A scheduled read that sends the state of everything it selects every cycle, a latest SensorThings
///   read or a current NGSI-v2 read, cannot write to the temporal API. Every cycle would send every
///   reading or entity again, and the temporal API would store each unchanged value once more. A
///   one-shot read of either into the temporal API is allowed, and so is a scheduled one that upserts.
///   An incremental NGSI-v2 read sends only the entities that changed, so it may write there on a
///   schedule, and it gives one record per entity, so it needs no series either.
///
/// # Errors
///
/// Returns [`PipelineError::SeriesRequiresTemporalOperation`],
/// [`PipelineError::RemoteReadNeedsSeries`] and [`PipelineError::ScheduledStateReadIntoTemporal`] for
/// the combinations above.
pub(crate) fn check_run_compatibility(
    inputs: &[InputConfig],
    destination: &Destination,
    temporal: Option<TemporalRepresentation>,
    schedule: Option<&Schedule>,
) -> Result<()> {
    let into_temporal_api = matches!(destination, Destination::ContextBroker { operation, .. } if *operation == BrokerOperationKind::Temporal);
    if temporal == Some(TemporalRepresentation::Series) && matches!(destination, Destination::ContextBroker { .. }) && !into_temporal_api {
        return Err(PipelineError::SeriesRequiresTemporalOperation);
    }
    if temporal.is_none()
        && let Some(service) = inputs.iter().find_map(|input| per_observation_read(&input.source))
    {
        return Err(PipelineError::RemoteReadNeedsSeries {
            read: service.settings().read().kind(),
            // The error names the root, while the lane keeps its own.
            root: Box::new(service.root().clone()),
        });
    }
    if schedule.is_some()
        && into_temporal_api
        && let Some((server, read)) = inputs.iter().find_map(|input| state_read(&input.source))
    {
        return Err(PipelineError::ScheduledStateReadIntoTemporal {
            server: Box::new(server),
            read,
        });
    }
    Ok(())
}

/// The server a lane reads the state of everything it selects from every cycle, with that read, if
/// it makes one: a SensorThings latest read, or an NGSI-v2 current read.
fn state_read(source: &LaneSource) -> Option<(Url, StateRead)> {
    match source {
        LaneSource::SensorThings(service) => match service.settings().read() {
            // The error names the root, while the lane keeps its own.
            ReadMode::Latest => Some((service.root().url().clone(), StateRead::Latest)),
            ReadMode::Range(_) | ReadMode::Incremental(_) => None,
        },
        LaneSource::NgsiV2 { broker, .. } => match broker.settings().read().kind() {
            // The error names the root, while the lane keeps its own.
            ReadKind::Current => Some((broker.root().url().clone(), StateRead::Current)),
            // An incremental read sends only what changed, one record per entity.
            ReadKind::Incremental => None,
        },
        LaneSource::Files(_) => None,
    }
}

/// The SensorThings server a lane reads one record per Observation from, if it reads one.
fn per_observation_read(source: &LaneSource) -> Option<&SensorThingsService> {
    match source {
        LaneSource::SensorThings(service) => match service.settings().read().kind().records() {
            SnapshotRecords::PerObservation => Some(service),
            SnapshotRecords::PerThing => None,
        },
        LaneSource::NgsiV2 { .. } | LaneSource::Files(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        error::PipelineError,
        input_config::{InputConfig, build_input_config},
        run_compatibility::check_run_compatibility,
        state_read::StateRead,
    };
    use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, run_code::RunCode};
    use cassiopeia_manifest::{
        input::ManifestInput,
        output::{ManifestOutput, destination::Destination, temporal::TemporalRepresentation},
        schedule::{Schedule, trigger::Trigger},
    };
    use cassiopeia_sensorthings::read_kind::ReadKind;
    use pretty_assertions::assert_eq;
    use serde_json::Map;
    use std::time::Duration;

    /// The lane of the input `json`.
    fn lane(json: &str) -> InputConfig {
        build_input_config(&serde_json::from_str::<ManifestInput>(json).unwrap(), &Map::new()).unwrap()
    }

    /// A lane that reads the latest readings of a SensorThings server.
    fn latest_lane() -> InputConfig {
        lane(r#"{"source": "https://h.example/v1.1", "format": "sensorthings", "mapping": "m.json5"}"#)
    }

    /// A broker destination with the operation `operation`.
    fn broker(operation: &str) -> Destination {
        let output: ManifestOutput = serde_json::from_str(&format!(
            r#"{{"target": "context-broker", "url": "http://localhost:1026/", "operation": "{operation}"}}"#
        ))
        .unwrap();
        output.destination().clone()
    }

    fn every_five_minutes() -> Schedule {
        Schedule::builder().trigger(Trigger::Every(Duration::from_mins(5))).build()
    }

    const SERIES: Option<TemporalRepresentation> = Some(TemporalRepresentation::Series);

    #[test]
    fn series_against_a_broker_requires_the_temporal_operation() {
        let result = check_run_compatibility(&[latest_lane()], &broker("upsert"), SERIES, None);

        assert!(matches!(result, Err(PipelineError::SeriesRequiresTemporalOperation)), "{result:?}");
    }

    #[test]
    fn a_scheduled_latest_read_into_the_temporal_api_is_refused() {
        let error = check_run_compatibility(&[latest_lane()], &broker("temporal"), SERIES, Some(&every_five_minutes())).unwrap_err();

        assert!(
            matches!(&error, PipelineError::ScheduledStateReadIntoTemporal { server, read: StateRead::Latest } if server.as_str() == "https://h.example/v1.1"),
            "{error:?}"
        );
        assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Run(RunCode::Misconfigured));
        assert!(error.to_string().contains("makes a `latest` read on a schedule"), "{error}");
        assert!(error.to_string().contains("would store each unchanged value once more"), "{error}");
    }

    /// A lane that reads every entity of an NGSI-v2 broker.
    fn current_lane() -> InputConfig {
        lane(r#"{"source": "https://h.example/v2", "format": "ngsi-v2", "mapping": "m.json5"}"#)
    }

    #[test]
    fn a_scheduled_current_read_of_a_broker_into_the_temporal_api_is_refused() {
        let error = check_run_compatibility(&[current_lane()], &broker("temporal"), SERIES, Some(&every_five_minutes())).unwrap_err();

        assert!(
            matches!(&error, PipelineError::ScheduledStateReadIntoTemporal { server, read: StateRead::Current } if server.as_str() == "https://h.example/v2"),
            "{error:?}"
        );
        assert!(
            error
                .to_string()
                .starts_with("The input `https://h.example/v2` makes a `current` read on a schedule into the temporal API"),
            "{error}"
        );
    }

    #[test]
    fn a_one_shot_current_read_into_the_temporal_api_is_allowed() {
        check_run_compatibility(&[current_lane()], &broker("temporal"), SERIES, None).unwrap();
    }

    #[test]
    fn a_scheduled_current_read_that_upserts_is_allowed() {
        check_run_compatibility(&[current_lane()], &broker("upsert"), None, Some(&every_five_minutes())).unwrap();
    }

    #[test]
    fn a_scheduled_ngsi_v2_snapshot_file_into_the_temporal_api_is_allowed() {
        let snapshot = lane(r#"{"source": "madrid-air-current.jsonl", "format": "ngsi-v2", "mapping": "m.json5"}"#);

        check_run_compatibility(&[snapshot], &broker("temporal"), SERIES, Some(&every_five_minutes())).unwrap();
    }

    #[test]
    fn a_current_read_needs_no_series() {
        check_run_compatibility(&[current_lane()], &file_output(), None, None).unwrap();
    }

    #[test]
    fn a_one_shot_latest_read_into_the_temporal_api_is_allowed() {
        check_run_compatibility(&[latest_lane()], &broker("temporal"), SERIES, None).unwrap();
    }

    #[test]
    fn a_scheduled_latest_upsert_is_allowed() {
        check_run_compatibility(&[latest_lane()], &broker("upsert"), None, Some(&every_five_minutes())).unwrap();
    }

    #[test]
    fn a_scheduled_snapshot_file_into_the_temporal_api_is_allowed() {
        let snapshot = lane(r#"{"source": "rivm.jsonl", "format": "sensorthings", "mapping": "m.json5"}"#);

        check_run_compatibility(&[snapshot], &broker("temporal"), SERIES, Some(&every_five_minutes())).unwrap();
    }

    /// A lane that reads the last day of readings of a SensorThings server.
    fn range_lane() -> InputConfig {
        lane(r#"{"source": "https://h.example/v1.1", "format": "sensorthings", "mapping": "m.json5", "sensorthings": {"read": {"range": {"last": "24h"}}}}"#)
    }

    fn file_output() -> Destination {
        let output: ManifestOutput = serde_json::from_str(r#"{"target": "file"}"#).unwrap();
        output.destination().clone()
    }

    #[test]
    fn a_range_read_without_series_is_refused() {
        let error = check_run_compatibility(&[range_lane()], &file_output(), None, None).unwrap_err();

        assert!(
            matches!(&error, PipelineError::RemoteReadNeedsSeries { read: ReadKind::Range, root } if root.url().as_str() == "https://h.example/v1.1"),
            "{error:?}"
        );
        assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Run(RunCode::Misconfigured));
        let message = error.to_string();
        assert!(message.contains("`range` read"), "{message}");
        assert!(message.contains(r#"output.temporal.representation: "series""#), "{message}");
    }

    /// A lane that reads the readings of a SensorThings server gained since its cursor's positions.
    fn incremental_lane() -> InputConfig {
        lane(
            r#"{"source": "https://h.example/v1.1", "format": "sensorthings", "mapping": "m.json5", "sensorthings": {"read": {"incremental": {"cursor": "rivm-air"}}}}"#,
        )
    }

    #[test]
    fn an_incremental_read_without_series_is_refused() {
        let error = check_run_compatibility(&[incremental_lane()], &broker("upsert"), None, None).unwrap_err();

        assert!(
            matches!(&error, PipelineError::RemoteReadNeedsSeries { read: ReadKind::Incremental, root } if root.url().as_str() == "https://h.example/v1.1"),
            "{error:?}"
        );
        assert!(error.to_string().contains("`incremental` read"), "{error}");
    }

    #[test]
    fn a_scheduled_incremental_read_into_the_temporal_api_is_allowed() {
        check_run_compatibility(&[incremental_lane()], &broker("temporal"), SERIES, Some(&every_five_minutes())).unwrap();
    }

    /// A lane that reads the entities of an NGSI-v2 broker modified since its cursor's position.
    fn incremental_broker_lane() -> InputConfig {
        lane(r#"{"source": "https://h.example/v2", "format": "ngsi-v2", "mapping": "m.json5", "ngsiV2": {"read": {"incremental": {"cursor": "madrid-air"}}}}"#)
    }

    #[test]
    fn a_scheduled_incremental_read_of_a_broker_into_the_temporal_api_is_allowed() {
        check_run_compatibility(&[incremental_broker_lane()], &broker("temporal"), SERIES, Some(&every_five_minutes())).unwrap();
    }

    #[test]
    fn an_incremental_read_into_current_state_files_is_allowed() {
        check_run_compatibility(&[incremental_broker_lane()], &file_output(), None, Some(&every_five_minutes())).unwrap();
    }

    #[test]
    fn a_range_read_into_series_files_is_allowed() {
        check_run_compatibility(&[range_lane()], &file_output(), SERIES, None).unwrap();
    }

    #[test]
    fn a_scheduled_range_read_into_the_temporal_api_is_allowed() {
        check_run_compatibility(&[range_lane()], &broker("temporal"), SERIES, Some(&every_five_minutes())).unwrap();
    }

    #[test]
    fn a_latest_read_without_series_is_allowed() {
        check_run_compatibility(&[latest_lane()], &file_output(), None, None).unwrap();
    }

    #[test]
    fn series_into_files_needs_no_broker_operation() {
        check_run_compatibility(&[latest_lane()], &file_output(), SERIES, Some(&every_five_minutes())).unwrap();
    }
}
