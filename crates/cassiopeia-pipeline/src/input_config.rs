use crate::error::Result;
use cassiopeia_collector::{file_extension::FileExtension, source::CollectorSource};
use cassiopeia_common::{
    context::mode::AtContextMode,
    format::DataFormat,
    max_body_size::MaxBodySize,
    request_header::RequestHeaders,
    schema_source::SchemaSource,
};
use cassiopeia_csv_dialect::statement::DialectStatement;
use cassiopeia_manifest::{
    input::{ManifestInput, remote_read::RemoteRead},
    mapping_binding::MappingBinding,
};
use cassiopeia_mapping::template::input_reading::InputReading;
use cassiopeia_ngsi_v2::{broker::NgsiV2Broker, selection::read_selection::Selection, settings::ngsi_v2_settings::NgsiV2Settings};
use cassiopeia_sensorthings::service::SensorThingsService;
use serde_json::{Map, Value};

/// The extension used to name a downloaded source whose format is not declared.
const DEFAULT_EXTENSION: &str = "dat";

/// One input lane resolved from a manifest input: where to collect from, with which request
/// headers and reading no response body past which maximum, its declared format, how its records are routed to mappings, and any per-input
/// `@context` override.
///
/// Each lane runs collector -> profiler -> ingestor -> expander independently before all lanes
/// merge at the resolver. A lane is read exactly once regardless of how many mappings its binding
/// carries, so a multi-collection source is never opened twice.
pub(crate) struct InputConfig {
    /// The source the lane's collector reads.
    pub(crate) source: LaneSource,
    /// The headers the collector attaches to every request that fetches the source.
    pub(crate) headers: RequestHeaders,
    /// The most bytes one response body the collector reads for the source may hold: the input's
    /// `maxBodySize`, or the default when it states none.
    pub(crate) max_body_size: MaxBodySize,
    /// The declared format, or `None` to auto-detect.
    pub(crate) format_override: Option<DataFormat>,
    /// What the input states about a CSV source's dialect; nothing when it states no `dialect`.
    pub(crate) dialect: DialectStatement,
    /// How this lane's records are routed to mappings.
    pub(crate) mapping_binding: MappingBinding,
    /// A per-input `@context` mode overriding the manifest-wide one.
    pub(crate) context_mode: Option<AtContextMode>,
    /// A per-input custom validation schema overriding the manifest-wide global schema for the types
    /// this lane produces. Resolved to an on-disk path once per cycle by schema resolution.
    pub(crate) schema: Option<SchemaSource>,
    /// What this lane's records are read with, carried beside every record the lane expands: the
    /// effective run variables, the manifest-global map (already overlaid by CLI `--var`) overlaid by
    /// this input's own `vars`, empty when the run declares none; and the zone a CSV input states
    /// its times are written in, as `dialect.timezone`.
    pub(crate) reading: InputReading,
}

/// Where a lane's records come from, which decides the collector that reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LaneSource {
    /// Files, local or downloaded, read as they are.
    Files(CollectorSource),
    /// A SensorThings API server, read into a snapshot file every cycle.
    SensorThings(SensorThingsService),
    /// An NGSI-v2 broker, read into a snapshot file every cycle.
    NgsiV2 {
        /// The broker and how it is read.
        broker: NgsiV2Broker,
        /// What the read asks the broker for, resolved from the input's settings and the collections
        /// its mappings route.
        selection: Selection,
    },
}

/// Builds a lane configuration from one manifest input.
///
/// `effective_global` is the run's global run-level variables (the manifest's `vars` already overlaid
/// by any CLI `--var`); this lane's own `vars` overlay it, per-input winning on a shared name.
///
/// # Errors
///
/// Returns [`PipelineError`](crate::error::PipelineError) when the declared format's file extension
/// is invalid.
pub(crate) fn build_input_config(input: &ManifestInput, effective_global: &Map<String, Value>) -> Result<InputConfig> {
    let format_override = (*input.format()).and_then(DataFormat::to_option);
    let source = match input.remote() {
        // The lane owns its service, while the manifest keeps its own.
        Some(RemoteRead::SensorThings(service)) => LaneSource::SensorThings(service.clone()),
        Some(RemoteRead::NgsiV2(broker)) => LaneSource::NgsiV2 {
            selection: selection_of(broker.settings(), input.mapping_binding()),
            // The lane owns its broker, while the manifest keeps its own.
            broker: broker.clone(),
        },
        None => LaneSource::Files(CollectorSource::Single {
            // The lane owns its source, while the manifest keeps its own.
            input: input.source().clone(),
            extension: FileExtension::new(format_override.map_or(DEFAULT_EXTENSION, |format| format.extension()))?,
        }),
    };

    Ok(InputConfig {
        source,
        // The lane owns its headers, while the manifest keeps its own.
        headers: input.headers().clone(),
        max_body_size: input.max_body_size().unwrap_or_default(),
        format_override,
        // The lane owns its statement and the zone it states, while the manifest keeps its own.
        dialect: input.dialect().clone().unwrap_or_default(),
        mapping_binding: input.mapping_binding().clone(),
        context_mode: input.context().clone(),
        schema: input.schema().clone(),
        reading: InputReading::new(
            merge_vars(effective_global, input.vars().as_ref()),
            input.dialect().as_ref().and_then(|dialect| dialect.notation().time_zone.clone()),
        ),
    })
}

/// What a read with `settings` asks for, for an input whose records are routed by `binding`: the
/// types its collections name when it routes collections, and none when one mapping takes every
/// record.
fn selection_of(settings: &NgsiV2Settings, binding: &MappingBinding) -> Selection {
    match binding {
        MappingBinding::Single { .. } => Selection::of_input(settings, []),
        MappingBinding::Collections { mappings } => Selection::of_input(settings, mappings.iter().map(|entry| entry.collection().as_str())),
    }
}

/// Overlays an input's own variables onto the effective global map, the per-input value winning on a
/// shared name. The result is cloned since each lane owns its own map, which its records share.
fn merge_vars(effective_global: &Map<String, Value>, per_input: Option<&Map<String, Value>>) -> Map<String, Value> {
    let mut merged = effective_global.clone();
    if let Some(per_input) = per_input {
        for (name, value) in per_input {
            merged.insert(name.clone(), value.clone());
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use crate::input_config::{LaneSource, build_input_config};
    use cassiopeia_common::{
        format::DataFormat,
        input::Input,
        max_body_size::MaxBodySize,
        request_header::{RequestHeader, RequestHeaders},
    };
    use cassiopeia_csv_dialect::{dialect_byte::DialectByte, statement::DialectStatement};
    use cassiopeia_manifest::{input::ManifestInput, mapping_binding::MappingBinding};
    use cassiopeia_ngsi_v2::selection::{entity_type_name::EntityTypeName, read_selection::Selection};
    use cassiopeia_time_zone::iana_time_zone::IanaTimeZone;
    use pretty_assertions::assert_eq;
    use serde_json::{Map, json};
    use std::{path::PathBuf, str::FromStr};

    /// Builds a manifest input over a local file source and the given declared format.
    fn manifest_input(format: DataFormat) -> ManifestInput {
        ManifestInput::builder()
            .source(Input::from_str("data.csv").unwrap())
            .mapping_binding(MappingBinding::Single {
                mapping: PathBuf::from("mapping.json5"),
            })
            .format(format.to_option())
            .build()
    }

    #[test]
    fn a_remote_inputs_headers_carry_through_to_the_lane() {
        let headers = RequestHeaders::new(vec![RequestHeader::new("X-Api-Key", "k").unwrap()]);
        let input = ManifestInput::builder()
            .source(Input::from_str("https://api.example/records").unwrap())
            .mapping_binding(MappingBinding::Single {
                mapping: PathBuf::from("mapping.json5"),
            })
            .build()
            .with_headers(headers.clone())
            .unwrap();

        let config = build_input_config(&input, &Map::new()).unwrap();

        assert_eq!(config.headers, headers);
    }

    #[test]
    fn an_input_without_headers_gives_its_lane_none() {
        let config = build_input_config(&manifest_input(DataFormat::Csv), &Map::new()).unwrap();

        assert!(config.headers.is_empty());
    }

    #[test]
    fn a_remote_inputs_maximum_carries_through_to_the_lane() {
        let input: ManifestInput =
            serde_json::from_str(r#"{"source": "https://data.example/archive.nc", "mapping": "m.json5", "maxBodySize": "8GiB"}"#).unwrap();

        let config = build_input_config(&input, &Map::new()).unwrap();

        assert_eq!(config.max_body_size, MaxBodySize::from_str("8GiB").unwrap());
    }

    #[test]
    fn an_input_that_states_no_maximum_gives_its_lane_the_default() {
        let config = build_input_config(&manifest_input(DataFormat::Csv), &Map::new()).unwrap();

        assert_eq!(config.max_body_size, MaxBodySize::default());
    }

    #[test]
    fn a_declared_format_carries_through_to_the_lane() {
        let config = build_input_config(&manifest_input(DataFormat::Csv), &Map::new()).unwrap();

        assert_eq!(config.format_override, Some(DataFormat::Csv));
        assert_eq!(
            config.mapping_binding,
            MappingBinding::Single {
                mapping: PathBuf::from("mapping.json5")
            }
        );
    }

    #[test]
    fn a_stated_dialect_carries_through_to_the_lane() {
        let input = ManifestInput::builder()
            .source(Input::from_str("data.csv").unwrap())
            .mapping_binding(MappingBinding::Single {
                mapping: PathBuf::from("mapping.json5"),
            })
            .format(Some(DataFormat::Csv))
            .dialect(Some(serde_json::from_str(r#"{"delimiter": ";"}"#).unwrap()))
            .build();

        let config = build_input_config(&input, &Map::new()).unwrap();

        assert_eq!(config.dialect.delimiter(), Some(DialectByte::SEMICOLON));
    }

    #[test]
    fn an_input_without_a_dialect_states_nothing_to_its_lane() {
        let config = build_input_config(&manifest_input(DataFormat::Csv), &Map::new()).unwrap();

        assert_eq!(config.dialect, DialectStatement::NOTHING);
    }

    #[test]
    fn an_auto_format_leaves_the_lane_without_an_override() {
        let config = build_input_config(&manifest_input(DataFormat::Auto), &Map::new()).unwrap();

        assert_eq!(config.format_override, None);
    }

    #[test]
    fn a_remote_source_builds_a_lane() {
        let input = ManifestInput::builder()
            .source(Input::from_str("http://example.com/data.json").unwrap())
            .mapping_binding(MappingBinding::Single {
                mapping: PathBuf::from("mapping.json5"),
            })
            .format(DataFormat::Json.to_option())
            .build();

        assert_eq!(build_input_config(&input, &Map::new()).unwrap().format_override, Some(DataFormat::Json));
    }

    #[test]
    fn a_remote_sensorthings_input_gives_its_lane_a_server_to_read() {
        let input: ManifestInput =
            serde_json::from_str(r#"{"source": "https://h.example/v1.1", "format": "sensorthings", "mapping": "m.json5", "sensorthings": {"pageSize": 10}}"#)
                .unwrap();

        let config = build_input_config(&input, &Map::new()).unwrap();

        assert_eq!(config.source, LaneSource::SensorThings(input.sensorthings().cloned().unwrap()));
        assert_eq!(config.format_override, Some(DataFormat::SensorThings));
    }

    #[test]
    fn a_local_snapshot_gives_its_lane_a_file_to_read() {
        let input: ManifestInput = serde_json::from_str(r#"{"source": "rivm.jsonl", "format": "sensorthings", "mapping": "m.json5"}"#).unwrap();

        let config = build_input_config(&input, &Map::new()).unwrap();

        assert!(matches!(config.source, LaneSource::Files(_)), "{:?}", config.source);
    }

    #[test]
    fn a_remote_ngsi_v2_input_gives_its_lane_a_broker_to_read() {
        let input: ManifestInput =
            serde_json::from_str(r#"{"source": "https://h.example/v2", "format": "ngsi-v2", "mapping": "m.json5", "ngsiV2": {"tenant": "smartcity"}}"#)
                .unwrap();

        let config = build_input_config(&input, &Map::new()).unwrap();

        let broker = input.ngsi_v2().cloned().unwrap();
        let selection = Selection::of_input(broker.settings(), []);
        assert_eq!(config.source, LaneSource::NgsiV2 { broker, selection });
        assert_eq!(config.format_override, Some(DataFormat::NgsiV2));
    }

    /// The types the lane of `input` selects, if it reads a broker and selects any.
    fn selected_types(input: &str) -> Option<Vec<String>> {
        let input: ManifestInput = serde_json::from_str(input).unwrap();
        match build_input_config(&input, &Map::new()).unwrap().source {
            LaneSource::NgsiV2 { selection, .. } => selection
                .types()
                .map(|types| types.as_slice().iter().map(EntityTypeName::as_str).map(str::to_owned).collect()),
            source @ (LaneSource::Files(_) | LaneSource::SensorThings(_)) => panic!("expected a broker, not {source:?}"),
        }
    }

    #[test]
    fn a_broker_input_with_mappings_selects_the_types_of_its_collections() {
        let types = selected_types(
            r#"{"source": "https://h.example/v2", "format": "ngsi-v2", "mappings": [{"collection": "Device", "mapping": "d.json5"}, {"collection": "AirQualityObserved", "mapping": "a.json5"}]}"#,
        );

        assert_eq!(types, Some(vec!["Device".to_owned(), "AirQualityObserved".to_owned()]));
    }

    #[test]
    fn a_broker_input_with_one_mapping_selects_no_types() {
        assert_eq!(
            selected_types(r#"{"source": "https://h.example/v2", "format": "ngsi-v2", "mapping": "m.json5"}"#),
            None
        );
    }

    #[test]
    fn a_broker_input_with_stated_types_selects_them_over_its_collections() {
        let types = selected_types(
            r#"{"source": "https://h.example/v2", "format": "ngsi-v2", "ngsiV2": {"types": ["Alert"]}, "mappings": [{"collection": "Device", "mapping": "d.json5"}]}"#,
        );

        assert_eq!(types, Some(vec!["Alert".to_owned()]));
    }

    #[test]
    fn a_local_ngsi_v2_snapshot_gives_its_lane_a_file_to_read() {
        let input: ManifestInput = serde_json::from_str(r#"{"source": "madrid-air-current.jsonl", "format": "ngsi-v2", "mapping": "m.json5"}"#).unwrap();

        let config = build_input_config(&input, &Map::new()).unwrap();

        assert!(matches!(config.source, LaneSource::Files(_)), "{:?}", config.source);
    }

    #[test]
    fn a_per_input_var_overrides_a_global_of_the_same_name() {
        let mut global = Map::new();
        global.insert("provider".to_string(), json!("Global"));
        global.insert("run".to_string(), json!("7"));

        let mut per_input = Map::new();
        per_input.insert("provider".to_string(), json!("Local"));

        let input = ManifestInput::builder()
            .source(Input::from_str("data.csv").unwrap())
            .mapping_binding(MappingBinding::Single {
                mapping: PathBuf::from("mapping.json5"),
            })
            .vars(Some(per_input))
            .build();

        let config = build_input_config(&input, &global).unwrap();

        // The per-input value wins on the shared name; the global-only entry still carries through.
        assert_eq!(config.reading.variables(), &json!({"provider": "Local", "run": "7"}));
    }

    #[test]
    fn a_lane_without_vars_carries_the_global_map_unchanged() {
        let mut global = Map::new();
        global.insert("valid_from".to_string(), json!("2026-08-04T16:00:00Z"));

        let config = build_input_config(&manifest_input(DataFormat::Csv), &global).unwrap();

        assert_eq!(config.reading.variables(), &json!({"valid_from": "2026-08-04T16:00:00Z"}));
    }

    #[test]
    fn the_zone_a_csv_input_states_is_the_lane_s_and_an_input_stating_none_has_none() {
        let dialect: DialectStatement = serde_json::from_value(json!({"timezone": "Europe/Vienna"})).unwrap();
        let input = ManifestInput::builder()
            .source(Input::from_str("data.csv").unwrap())
            .mapping_binding(MappingBinding::Single {
                mapping: PathBuf::from("mapping.json5"),
            })
            .format(DataFormat::Csv.to_option())
            .dialect(Some(dialect))
            .build();

        let config = build_input_config(&input, &Map::new()).unwrap();

        assert_eq!(config.reading.zone(), Some(IanaTimeZone::named("Europe/Vienna").unwrap().zone()));
        assert_eq!(build_input_config(&manifest_input(DataFormat::Csv), &Map::new()).unwrap().reading.zone(), None);
    }
}
