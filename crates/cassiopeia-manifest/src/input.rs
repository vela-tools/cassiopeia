use crate::{
    environment::templated,
    error::ManifestError,
    mapping_binding::{CollectionMapping, MappingBinding},
};
use cassiopeia_common::{
    context::mode::AtContextMode,
    format::DataFormat,
    input::Input,
    masked_url::MaskedUrl,
    request_header::RequestHeaders,
    schema_source::SchemaSource,
};
use cassiopeia_csv_dialect::statement::DialectStatement;
use cassiopeia_cursor_store::cursor_name::CursorName;
use cassiopeia_sensorthings::{
    service::SensorThingsService,
    service_root::ServiceRoot,
    settings::{historical_locations::HistoricalLocations, read_mode::ReadMode, sensorthings_settings::SensorThingsSettings, things::Things},
};
use getset::Getters;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use typed_builder::TypedBuilder;

/// One source a run reads, together with how its records are routed to mappings.
///
/// Validation runs through [`TryFrom<ManifestInputRaw>`], the same `try_from` idiom
/// [`Inputs`](crate::inputs::Inputs) uses, because serde's `flatten` is incompatible with
/// `deny_unknown_fields`: the raw struct keeps the strict field check while the validated struct
/// holds the resolved [`MappingBinding`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Getters, TypedBuilder)]
#[serde(try_from = "ManifestInputRaw", into = "ManifestInputRaw")]
pub struct ManifestInput {
    /// The file or URL the records are read from. A URL may read environment variables, and shows
    /// itself with their values masked.
    #[getset(get = "pub")]
    source: Input,

    /// How this source's records are routed to mappings.
    #[getset(get = "pub")]
    mapping_binding: MappingBinding,

    /// The source format, detected from the source itself when it is not stated.
    #[builder(default = None)]
    #[getset(get = "pub")]
    format: Option<DataFormat>,

    /// What the source's CSV dialect is stated to be: each stated member wins over detection, and
    /// detection settles the rest. Only a source declared as CSV may state one.
    #[builder(default = None)]
    #[getset(get = "pub")]
    dialect: Option<DialectStatement>,

    /// An `@context` mode for this source alone, overriding the output-level mode.
    #[builder(default = None)]
    #[getset(get = "pub")]
    context: Option<AtContextMode>,

    /// A custom validation schema for the types this source produces, overriding the output-level
    /// global schema for those types. Local file or remote URL; absent leaves the global schema (or
    /// the Smart Data Models convention) in force. Mirrors `context`: the schema override is never
    /// declared on the mapping, only here or on the output.
    #[builder(default = None)]
    #[getset(get = "pub")]
    schema: Option<SchemaSource>,

    /// Run-level variables visible to this source's records alone, overriding a manifest-global
    /// [`vars`](crate::manifest::Manifest::vars) of the same name. Mirrors `context`/`schema`: a
    /// per-input override declared here, never on the mapping. Read in a mapping as `{{ vars.<name> }}`.
    #[builder(default = None)]
    #[getset(get = "pub")]
    vars: Option<serde_json::Map<String, serde_json::Value>>,

    /// The SensorThings API server a remote `format: "sensorthings"` input reads, and how it reads
    /// it; `None` for every other input, a local snapshot among them.
    #[builder(default = None)]
    #[getset(get = "pub")]
    sensorthings: Option<SensorThingsService>,

    /// Extra HTTP headers sent on every request that fetches this source, typically carrying an API
    /// key. Only a remote source may declare any, so the builder leaves the set empty and
    /// [`ManifestInput::with_headers`] attaches it once the source is known to be remote.
    #[builder(default, setter(skip))]
    #[getset(get = "pub")]
    headers: RequestHeaders,
}

impl ManifestInput {
    /// Attaches the headers sent on every request that fetches this input's source.
    ///
    /// # Errors
    ///
    /// Returns [`ManifestError::HeadersOnLocalSource`] when `headers` is not empty and the source is
    /// a local file, which is read without any request to carry them.
    pub fn with_headers(self, headers: RequestHeaders) -> Result<ManifestInput, ManifestError> {
        if let Input::Local(path) = &self.source
            && !headers.is_empty()
        {
            // The error names the path, while the input it came from is dropped.
            return Err(ManifestError::HeadersOnLocalSource { path: path.clone() });
        }

        Ok(ManifestInput { headers, ..self })
    }

    /// Resolves the input's relative local paths against `directory`: its `source`, its mappings, and
    /// a local `context` file. Absolute paths and URLs are kept as they are.
    ///
    /// A local `schema` is left as written, because it is resolved next to the input's mapping, which
    /// this already places under `directory`.
    #[must_use]
    pub fn resolved_against(self, directory: &Path) -> ManifestInput {
        ManifestInput {
            source: self.source.resolved_against(directory),
            mapping_binding: self.mapping_binding.resolved_against(directory),
            context: self.context.map(|context| context.resolved_against(directory)),
            ..self
        }
    }

    /// The cursor this input reads incrementally through, whatever kind of input it is, or `None`
    /// when it reads otherwise. A SensorThings input names it in its `read.incremental` settings.
    #[must_use]
    pub(crate) fn cursor(&self) -> Option<&CursorName> {
        self.sensorthings.as_ref().and_then(|service| service.settings().read().cursor())
    }

    /// The URL this input names when it is declared `ngsi-v2`, which reads a snapshot file, so a
    /// URL is no source it reads.
    pub(crate) fn remote_ngsi_v2_source(&self) -> Option<&MaskedUrl> {
        match &self.source {
            Input::Remote(url) if self.format.and_then(DataFormat::to_option) == Some(DataFormat::NgsiV2) => Some(url),
            Input::Remote(_) | Input::Local(_) => None,
        }
    }
}

/// The on-the-wire shape of a manifest input, before its mapping binding is validated.
///
/// `mapping` and `mappings` are the two mutually exclusive ways to bind mappings; exactly one must
/// be present. Keeping them as sibling optional fields lets `deny_unknown_fields` stay in force,
/// which a `flatten`ed enum would forbid.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ManifestInputRaw {
    #[serde(deserialize_with = "templated::source")]
    source: Input,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mapping: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mappings: Option<Vec<CollectionMapping>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    format: Option<DataFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dialect: Option<DialectStatement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context: Option<AtContextMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schema: Option<SchemaSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    vars: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sensorthings: Option<SensorThingsSettings>,
    #[serde(default, skip_serializing_if = "RequestHeaders::is_empty", deserialize_with = "templated::input_headers")]
    headers: RequestHeaders,
}

impl TryFrom<ManifestInputRaw> for ManifestInput {
    type Error = ManifestError;

    fn try_from(raw: ManifestInputRaw) -> Result<ManifestInput, ManifestError> {
        let mapping_binding = build_binding(raw.mapping, raw.mappings, raw.format)?;
        if raw.dialect.is_some() && raw.format.and_then(DataFormat::to_option) != Some(DataFormat::Csv) {
            return Err(ManifestError::DialectWithoutCsvFormat);
        }
        let sensorthings = sensorthings_service(&raw.source, raw.format, raw.sensorthings)?;

        ManifestInput {
            source: raw.source,
            mapping_binding,
            format: raw.format,
            dialect: raw.dialect,
            context: raw.context,
            schema: raw.schema,
            vars: raw.vars,
            sensorthings,
            headers: RequestHeaders::default(),
        }
        .with_headers(raw.headers)
    }
}

impl From<ManifestInput> for ManifestInputRaw {
    fn from(input: ManifestInput) -> ManifestInputRaw {
        let (mapping, mappings) = match input.mapping_binding {
            MappingBinding::Single { mapping } => (Some(mapping), None),
            MappingBinding::Collections { mappings } => (None, Some(mappings)),
        };

        ManifestInputRaw {
            source: input.source,
            mapping,
            mappings,
            format: input.format,
            dialect: input.dialect,
            context: input.context,
            schema: input.schema,
            vars: input.vars,
            sensorthings: input.sensorthings.map(SensorThingsService::into_settings),
            headers: input.headers,
        }
    }
}

/// The SensorThings server a `format: "sensorthings"` input reads, checked against its source.
///
/// A remote source is the server's service root, and every request is built on it, so it must be one,
/// and it must read nothing from the environment: credentials go in `headers`, which keeps every URL
/// a read requests, logs and writes free of them. Without settings, a remote input reads with the
/// defaults. A latest read reads no `HistoricalLocations`, since its record's `location` already is the
/// Thing's last known place, so settings that ask one for them are refused. A range or an incremental
/// read lists no Thing, since it gives one record per Observation and a Thing without data streams
/// has none, so settings that ask one to list Things are refused. A local source is a snapshot, read
/// as it was collected, so it takes no settings; and settings on an input of another format describe
/// nothing the source is.
fn sensorthings_service(
    source: &Input,
    format: Option<DataFormat>,
    settings: Option<SensorThingsSettings>,
) -> Result<Option<SensorThingsService>, ManifestError> {
    if format.and_then(DataFormat::to_option) != Some(DataFormat::SensorThings) {
        return match settings {
            Some(_) => Err(ManifestError::SensorThingsSettingsWithoutFormat),
            None => Ok(None),
        };
    }
    match source {
        Input::Local(path) => match settings {
            // The error names the path, while the input it came from is dropped.
            Some(_) => Err(ManifestError::SensorThingsSettingsOnSnapshot { path: path.clone() }),
            None => Ok(None),
        },
        Input::Remote(url) => {
            if !url.secrets().is_empty() {
                // The error names the URL, while the input keeps its own.
                return Err(ManifestError::ServiceRootReadsEnvironment { url: Box::new(url.clone()) });
            }
            // The root owns its URL, while the input keeps the source it names.
            let root = ServiceRoot::try_from(url.url().clone()).map_err(|source| ManifestError::NotAServiceRoot {
                // The error names the URL, while the input keeps its own.
                url: Box::new(url.clone()),
                source,
            })?;
            let settings = settings.unwrap_or_default();
            if let (ReadMode::Latest, HistoricalLocations::Requested) = (settings.read(), settings.historical_locations()) {
                // The error names the URL, while the input keeps its own.
                return Err(ManifestError::HistoricalLocationsOnLatestRead { url: Box::new(url.clone()) });
            }
            if let (ReadMode::Range(_) | ReadMode::Incremental(_), Things::Every | Things::Filtered(_)) = (settings.read(), settings.things()) {
                return Err(ManifestError::ThingsOnObservationRead {
                    // The error names the URL, while the input keeps its own.
                    url: Box::new(url.clone()),
                    read: settings.read().kind(),
                });
            }
            Ok(Some(SensorThingsService::new(root, settings)))
        }
    }
}

/// Validates the two mapping fields into a single [`MappingBinding`].
///
/// The format check is skipped when the format is `Auto`/omitted: the runtime router in the expander
/// is the backstop for a collections binding whose format is only known once the source is read.
fn build_binding(mapping: Option<PathBuf>, mappings: Option<Vec<CollectionMapping>>, format: Option<DataFormat>) -> Result<MappingBinding, ManifestError> {
    match (mapping, mappings) {
        (Some(_), Some(_)) => Err(ManifestError::ConflictingMappingBinding),
        (None, None) => Err(ManifestError::MissingMappingBinding),
        (Some(mapping), None) => Ok(MappingBinding::Single { mapping }),
        (None, Some(mappings)) => {
            if mappings.is_empty() {
                return Err(ManifestError::EmptyCollections);
            }

            let mut seen = HashSet::with_capacity(mappings.len());
            for entry in &mappings {
                if !seen.insert(entry.collection()) {
                    return Err(ManifestError::DuplicateCollection(entry.collection().clone()));
                }
            }

            if let Some(format) = format.and_then(DataFormat::to_option)
                && !format.supports_collections()
            {
                return Err(ManifestError::CollectionsUnsupportedByFormat(format));
            }

            Ok(MappingBinding::Collections { mappings })
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        error::ManifestError,
        input::{ManifestInput, ManifestInputRaw},
        mapping_binding::{CollectionMapping, MappingBinding},
    };
    use cassiopeia_common::{
        collection::CollectionName,
        context::mode::AtContextMode,
        environment::{
            secret::{Secret, Secrets},
            variable_name::VariableName,
        },
        format::DataFormat,
        input::Input,
        masked_url::MaskedUrl,
        request_header::{RequestHeader, RequestHeaders},
        schema_source::SchemaSource,
    };
    use cassiopeia_csv_dialect::{dialect_byte::DialectByte, preamble::Preamble};
    use cassiopeia_cursor_store::cursor_name::CursorName;
    use cassiopeia_sensorthings::{
        service_root::ServiceRootError,
        settings::{entity_filter::EntityFilter, historical_locations::HistoricalLocations, sensorthings_settings::SensorThingsSettings, things::Things},
    };
    use pretty_assertions::assert_eq;
    use secrecy::SecretString;
    use std::{
        path::{Path, PathBuf},
        str::FromStr,
    };
    use url::Url;

    fn parse(json: &str) -> Result<ManifestInput, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn a_lone_mapping_becomes_a_single_binding() {
        let input = parse(r#"{"source": "data/stations.csv", "mapping": "mappings/station.json5"}"#).unwrap();

        assert_eq!(input.source(), &Input::Local(PathBuf::from("data/stations.csv")));
        assert_eq!(
            input.mapping_binding(),
            &MappingBinding::Single {
                mapping: PathBuf::from("mappings/station.json5")
            }
        );
        assert_eq!(input.format(), &None);
    }

    #[test]
    fn a_mappings_list_becomes_a_collections_binding() {
        let input = parse(r#"{"source": "data/sensors.kml", "mappings": [{"collection": "A", "mapping": "a.json5"}]}"#).unwrap();

        assert_eq!(
            input.mapping_binding(),
            &MappingBinding::Collections {
                mappings: vec![CollectionMapping::new(CollectionName::from("A"), PathBuf::from("a.json5"))],
            }
        );
    }

    #[test]
    fn reads_a_format_and_a_context_override() {
        let input = parse(r#"{"source": "data/a.csv", "mapping": "m.json5", "format": "csv", "context": "none", "schema": "a.schema.json"}"#).unwrap();

        assert_eq!(input.format(), &Some(DataFormat::Csv));
        assert_eq!(input.context(), &Some(AtContextMode::None));
        assert_eq!(input.schema(), &Some(SchemaSource::Local(PathBuf::from("a.schema.json"))));
    }

    #[test]
    fn reads_per_input_vars() {
        let input = parse(r#"{"source": "data/a.csv", "mapping": "m.json5", "vars": {"provider": "SenLab", "run": 7}}"#).unwrap();

        let vars = input.vars().as_ref().unwrap();
        assert_eq!(vars.get("provider"), Some(&serde_json::json!("SenLab")));
        assert_eq!(vars.get("run"), Some(&serde_json::json!(7)));
    }

    #[test]
    fn a_per_input_vars_map_round_trips_through_serialization() {
        let input = parse(r#"{"source": "a.csv", "mapping": "m.json5", "vars": {"valid_from": "2026-08-04T16:00:00Z"}}"#).unwrap();

        let json = serde_json::to_string(&input).unwrap();
        assert_eq!(parse(&json).unwrap(), input);
    }

    #[test]
    fn an_input_resolves_its_source_mapping_and_context_but_not_its_schema_against_the_given_directory() {
        let input = parse(r#"{"source": "data/a.csv", "mapping": "m.json5", "context": "ctx.jsonld", "schema": "a.schema.json"}"#)
            .unwrap()
            .resolved_against(Path::new("runs/city"));

        assert_eq!(input.source(), &Input::Local(PathBuf::from("runs/city/data/a.csv")));
        assert_eq!(
            input.mapping_binding(),
            &MappingBinding::Single {
                mapping: PathBuf::from("runs/city/m.json5")
            }
        );
        assert_eq!(input.context(), &Some(AtContextMode::Local(PathBuf::from("runs/city/ctx.jsonld"))));
        assert_eq!(input.schema(), &Some(SchemaSource::Local(PathBuf::from("a.schema.json"))));
    }

    #[test]
    fn an_input_keeps_its_absolute_paths_and_urls_when_resolved() {
        let input = parse(r#"{"source": "https://api.example/records", "mapping": "/srv/m.json5", "context": "https://example.org/ctx.jsonld"}"#)
            .unwrap()
            .resolved_against(Path::new("runs/city"));

        assert_eq!(input.source().to_string(), "https://api.example/records");
        assert_eq!(
            input.mapping_binding(),
            &MappingBinding::Single {
                mapping: PathBuf::from("/srv/m.json5")
            }
        );
        assert_eq!(
            input.context(),
            &Some(AtContextMode::Explicit(Url::parse("https://example.org/ctx.jsonld").unwrap()))
        );
    }

    #[test]
    fn declaring_both_mapping_and_mappings_is_rejected() {
        let error = parse(r#"{"source": "a.kml", "mapping": "m.json5", "mappings": [{"collection": "A", "mapping": "a.json5"}]}"#).unwrap_err();
        assert!(error.to_string().contains("not both"));
    }

    #[test]
    fn declaring_neither_mapping_nor_mappings_is_rejected() {
        assert!(parse(r#"{"source": "data/stations.csv"}"#).is_err());
    }

    #[test]
    fn an_empty_mappings_list_is_rejected() {
        assert!(parse(r#"{"source": "a.kml", "mappings": []}"#).is_err());
    }

    #[test]
    fn a_duplicate_collection_label_is_rejected() {
        let error =
            parse(r#"{"source": "a.kml", "mappings": [{"collection": "A", "mapping": "a.json5"}, {"collection": "A", "mapping": "b.json5"}]}"#).unwrap_err();
        assert!(error.to_string().contains("'A'"));
    }

    #[test]
    fn collections_under_a_non_collection_format_are_rejected() {
        let error = parse(r#"{"source": "a.csv", "format": "csv", "mappings": [{"collection": "A", "mapping": "a.json5"}]}"#).unwrap_err();
        assert!(error.to_string().contains("does not support multiple collections"));
    }

    #[test]
    fn collections_under_kml_are_accepted() {
        assert!(parse(r#"{"source": "a.kml", "format": "kml", "mappings": [{"collection": "A", "mapping": "a.json5"}]}"#).is_ok());
    }

    #[test]
    fn collections_under_json_are_accepted() {
        let input =
            parse(r#"{"source": "monitor.json", "format": "json", "mappings": [{"collection": "data.monitors.lines", "mapping": "line.json5"}]}"#).unwrap();

        assert_eq!(
            input.mapping_binding(),
            &MappingBinding::Collections {
                mappings: vec![CollectionMapping::new(CollectionName::from("data.monitors.lines"), PathBuf::from("line.json5"))],
            }
        );
    }

    #[test]
    fn a_local_snapshot_loads_without_settings() {
        let input = parse(r#"{"source": "rivm.jsonl", "format": "sensorthings", "mapping": "air-quality-observed.json5"}"#).unwrap();

        assert_eq!(input.format(), &Some(DataFormat::SensorThings));
        assert_eq!(input.source(), &Input::Local(PathBuf::from("rivm.jsonl")));
    }

    #[test]
    fn a_local_ngsi_v2_snapshot_loads_without_settings() {
        let input = parse(r#"{"source": "madrid-air-current.jsonl", "format": "ngsi-v2", "mapping": "device.json5"}"#).unwrap();

        assert_eq!(input.format(), &Some(DataFormat::NgsiV2));
        assert_eq!(input.source(), &Input::Local(PathBuf::from("madrid-air-current.jsonl")));
        assert_eq!(input.sensorthings(), &None);
    }

    #[test]
    fn a_local_ngsi_v2_snapshot_loads_without_a_format() {
        let input = parse(r#"{"source": "madrid-air-current.jsonl", "mapping": "device.json5"}"#).unwrap();

        assert_eq!(input.format(), &None);
    }

    #[test]
    fn a_local_ngsi_v2_snapshot_routes_its_entity_types_to_their_mappings() {
        let input = parse(
            r#"{"source": "madrid-air-current.jsonl", "format": "ngsi-v2", "mappings": [{"collection": "AirQualityObserved", "mapping": "air-quality-observed.json5"}, {"collection": "Device", "mapping": "device.json5"}]}"#,
        )
        .unwrap();

        assert_eq!(
            input.mapping_binding(),
            &MappingBinding::Collections {
                mappings: vec![
                    CollectionMapping::new(CollectionName::from("AirQualityObserved"), PathBuf::from("air-quality-observed.json5")),
                    CollectionMapping::new(CollectionName::from("Device"), PathBuf::from("device.json5")),
                ],
            }
        );
    }

    #[test]
    fn an_ngsi_v2_input_names_a_url_it_cannot_read() {
        let remote = parse(r#"{"source": "https://orion.example.org/v2", "format": "ngsi-v2", "mapping": "device.json5"}"#).unwrap();
        let local = parse(r#"{"source": "madrid-air-current.jsonl", "format": "ngsi-v2", "mapping": "device.json5"}"#).unwrap();
        let json = parse(r#"{"source": "https://orion.example.org/v2/entities", "format": "json", "mapping": "device.json5"}"#).unwrap();

        assert_eq!(
            remote.remote_ngsi_v2_source().map(ToString::to_string),
            Some("https://orion.example.org/v2".to_owned())
        );
        assert_eq!(local.remote_ngsi_v2_source(), None);
        assert_eq!(json.remote_ngsi_v2_source(), None);
    }

    #[test]
    fn the_kebab_case_spelling_is_accepted() {
        let input = parse(r#"{"source": "rivm.jsonl", "format": "sensor-things", "mapping": "air-quality-observed.json5"}"#).unwrap();

        assert_eq!(input.format(), &Some(DataFormat::SensorThings));
    }

    #[test]
    fn a_sensorthings_input_with_collections_is_refused() {
        let error = parse(r#"{"source": "rivm.jsonl", "format": "sensorthings", "mappings": [{"collection": "A", "mapping": "a.json5"}]}"#).unwrap_err();

        assert!(
            error.to_string().contains("The format 'SensorThings' does not support multiple collections"),
            "{error}"
        );
    }

    #[test]
    fn a_sensorthings_input_loads_with_defaults() {
        let input = parse(r#"{"source": "https://api-samenmeten.rivm.nl/v1.0/", "format": "sensorthings", "mapping": "m.json5"}"#).unwrap();

        let service = input.sensorthings().as_ref().unwrap();
        assert_eq!(service.root().url().as_str(), "https://api-samenmeten.rivm.nl/v1.0");
        assert_eq!(service.settings(), &SensorThingsSettings::default());
    }

    #[test]
    fn stated_sensorthings_settings_are_kept() {
        let input = parse(
            r#"{"source": "https://h.example/v1.1", "format": "sensorthings", "mapping": "m.json5", "sensorthings": {"datastreams": "endswith(name,'-pm10')", "pageSize": 10}}"#,
        )
        .unwrap();

        let settings = input.sensorthings().as_ref().unwrap().settings();
        assert_eq!(settings.datastreams().as_ref().map(EntityFilter::as_str), Some("endswith(name,'-pm10')"));
        assert_eq!(settings.page_size().get(), 10);
    }

    #[test]
    fn sensorthings_settings_without_the_format_are_refused() {
        for format in ["", r#", "format": "json""#] {
            let error = parse(&format!(
                r#"{{"source": "https://h.example/v1.1", "mapping": "m.json5"{format}, "sensorthings": {{}}}}"#
            ))
            .unwrap_err();

            assert!(error.to_string().contains("must declare 'format: \"sensorthings\"'"), "{error}");
        }
    }

    #[test]
    fn historical_locations_are_refused_on_a_latest_read_naming_the_setting() {
        for read in ["", r#", "read": "latest""#] {
            let error = parse(&format!(
                r#"{{"source": "https://h.example/v1.1", "format": "sensorthings", "mapping": "m.json5", "sensorthings": {{"historicalLocations": true{read}}}}}"#
            ))
            .unwrap_err();

            assert!(
                error
                    .to_string()
                    .contains("The SensorThings input 'https://h.example/v1.1' sets 'historicalLocations: true' with 'read: \"latest\"'"),
                "{error}"
            );
        }
    }

    #[test]
    fn only_an_input_that_reads_incrementally_names_a_cursor() {
        let incremental = parse(
            r#"{"source": "https://h.example/v1.1", "format": "sensorthings", "mapping": "m.json5", "sensorthings": {"read": {"incremental": {"cursor": "rivm-air"}}}}"#,
        )
        .unwrap();
        let latest = parse(r#"{"source": "https://h.example/v1.1", "format": "sensorthings", "mapping": "m.json5"}"#).unwrap();
        let snapshot = parse(r#"{"source": "rivm.jsonl", "format": "sensorthings", "mapping": "m.json5"}"#).unwrap();

        assert_eq!(incremental.cursor().map(CursorName::as_str), Some("rivm-air"));
        assert_eq!(latest.cursor(), None);
        assert_eq!(snapshot.cursor(), None);
    }

    #[test]
    fn historical_locations_are_kept_on_a_range_or_incremental_read() {
        for read in [r#"{"range": {"last": "24h"}}"#, r#"{"incremental": {"cursor": "bus-12"}}"#] {
            let input = parse(&format!(
                r#"{{"source": "https://h.example/v1.1", "format": "sensorthings", "mapping": "m.json5", "sensorthings": {{"historicalLocations": true, "read": {read}}}}}"#
            ))
            .unwrap();

            assert_eq!(
                input.sensorthings().as_ref().unwrap().settings().historical_locations(),
                HistoricalLocations::Requested,
                "{read}"
            );
        }
    }

    #[test]
    fn things_are_refused_on_a_range_or_incremental_read_naming_the_setting() {
        for (read, named) in [
            (r#"{"range": {"last": "24h"}}"#, "'read: { range: ... }'"),
            (r#"{"incremental": {"cursor": "c"}}"#, "'read: { incremental: ... }'"),
        ] {
            for things in ["true", r#""startswith(name,'ILM_')""#] {
                let error = parse(&format!(
                    r#"{{"source": "https://h.example/v1.1", "format": "sensorthings", "mapping": "m.json5", "sensorthings": {{"things": {things}, "read": {read}}}}}"#
                ))
                .unwrap_err();

                assert!(
                    error.to_string().starts_with(&format!(
                        "The SensorThings input 'https://h.example/v1.1' sets 'things' with {named}; only a latest read lists Things"
                    )),
                    "{error}"
                );
            }
        }
    }

    #[test]
    fn things_are_kept_on_a_latest_read_and_false_on_any_read() {
        let latest =
            parse(r#"{"source": "https://h.example/v1.1", "format": "sensorthings", "mapping": "m.json5", "sensorthings": {"things": true}}"#).unwrap();
        assert_eq!(latest.sensorthings().as_ref().unwrap().settings().things(), &Things::Every);

        for read in [r#"{"range": {"last": "24h"}}"#, r#"{"incremental": {"cursor": "c"}}"#] {
            let input = parse(&format!(
                r#"{{"source": "https://h.example/v1.1", "format": "sensorthings", "mapping": "m.json5", "sensorthings": {{"things": false, "read": {read}}}}}"#
            ))
            .unwrap();

            assert_eq!(input.sensorthings().as_ref().unwrap().settings().things(), &Things::OfDatastreams, "{read}");
        }
    }

    #[test]
    fn settings_on_a_local_snapshot_are_refused() {
        let error = parse(r#"{"source": "rivm.jsonl", "format": "sensorthings", "mapping": "m.json5", "sensorthings": {}}"#).unwrap_err();

        assert!(error.to_string().contains("'rivm.jsonl' is a SensorThings snapshot file"), "{error}");
    }

    #[test]
    fn a_remote_source_that_is_no_service_root_is_refused() {
        let error = parse(r#"{"source": "https://h.example/api", "format": "sensorthings", "mapping": "m.json5"}"#).unwrap_err();

        assert!(error.to_string().contains("'https://h.example/api' is no service root"), "{error}");
    }

    #[test]
    fn a_remote_source_that_is_no_service_root_names_why() {
        let raw = |source: &str| ManifestInputRaw {
            source: Input::Remote(MaskedUrl::plain(Url::parse(source).unwrap())),
            mapping: Some(PathBuf::from("m.json5")),
            mappings: None,
            format: Some(DataFormat::SensorThings),
            dialect: None,
            context: None,
            schema: None,
            vars: None,
            sensorthings: None,
            headers: RequestHeaders::default(),
        };

        for (source, reason) in [
            ("https://h.example/api", ServiceRootError::MissingVersion),
            ("https://h.example/v2.0", ServiceRootError::UnsupportedVersion("v2.0".into())),
            ("https://user:pass@h.example/v1.1", ServiceRootError::Credentials),
            ("https://h.example/v1.1?x=1", ServiceRootError::Query),
            ("https://h.example/v1.1#top", ServiceRootError::Fragment),
            ("ftp://h.example/v1.1", ServiceRootError::Scheme { scheme: "ftp".into() }),
        ] {
            let error = ManifestInput::try_from(raw(source)).unwrap_err();

            assert!(
                matches!(&error, ManifestError::NotAServiceRoot { source, .. } if *source == reason),
                "{source}: {error}"
            );
        }
    }

    #[test]
    fn a_service_root_reading_the_environment_is_refused() {
        let mut secrets = Secrets::new();
        secrets.insert(Secret::new(VariableName::from_str("PATH_KEY").unwrap(), &SecretString::from("k3y")));
        let raw = ManifestInputRaw {
            source: Input::Remote(MaskedUrl::with_secrets(Url::parse("https://h.example/k3y/v1.1").unwrap(), secrets)),
            mapping: Some(PathBuf::from("m.json5")),
            mappings: None,
            format: Some(DataFormat::SensorThings),
            dialect: None,
            context: None,
            schema: None,
            vars: None,
            sensorthings: None,
            headers: RequestHeaders::default(),
        };

        let error = ManifestInput::try_from(raw).unwrap_err();

        assert!(matches!(error, ManifestError::ServiceRootReadsEnvironment { .. }), "{error}");
        assert!(
            error.to_string().contains("'https://h.example/${PATH_KEY}/v1.1' reads the environment"),
            "{error}"
        );
        assert!(!error.to_string().contains("k3y"), "{error}");
    }

    #[test]
    fn a_sensorthings_input_round_trips_through_serialization() {
        let input =
            parse(r#"{"source": "https://h.example/v1.1", "format": "sensorthings", "mapping": "m.json5", "sensorthings": {"delay": "200ms"}}"#).unwrap();

        let json = serde_json::to_string(&input).unwrap();

        assert_eq!(parse(&json).unwrap(), input);
    }

    #[test]
    fn an_input_of_another_format_reads_no_server() {
        let input = parse(r#"{"source": "https://h.example/v1.1", "format": "json", "mapping": "m.json5"}"#).unwrap();

        assert_eq!(input.sensorthings(), &None);
    }

    #[test]
    fn collections_with_an_omitted_format_defer_to_the_runtime_router() {
        assert!(parse(r#"{"source": "a.kml", "mappings": [{"collection": "A", "mapping": "a.json5"}]}"#).is_ok());
    }

    #[test]
    fn a_collections_input_round_trips_through_serialization() {
        let input = parse(r#"{"source": "a.kml", "format": "kml", "mappings": [{"collection": "Camera Area", "mapping": "a.json5"}, {"collection": "Flowcount", "mapping": "b.json5"}]}"#).unwrap();

        let json = serde_json::to_string(&input).unwrap();
        let restored = parse(&json).unwrap();
        assert_eq!(restored, input);
    }

    #[test]
    fn an_unrecognised_field_is_rejected() {
        assert!(parse(r#"{"source": "a.csv", "mapping": "m.json5", "unknownField": "x"}"#).is_err());
    }

    #[test]
    fn a_csv_input_reads_its_stated_dialect() {
        let input =
            parse(r#"{"source": "a.csv", "mapping": "m.json5", "format": "csv", "dialect": {"delimiter": ";", "skipRows": 1, "nullValues": ["NE"]}}"#).unwrap();
        let dialect = input.dialect().as_ref().unwrap();

        assert_eq!(dialect.delimiter(), Some(DialectByte::SEMICOLON));
        assert_eq!(dialect.skip_rows(), Some(Preamble::new(1)));
        assert!(dialect.notation().is_null_token("NE"));
    }

    #[test]
    fn a_stated_dialect_round_trips_through_serialization() {
        let input =
            parse(r#"{"source": "a.csv", "mapping": "m.json5", "format": "csv", "dialect": {"encoding": "latin1", "headerRows": 3, "decimalSeparator": ","}}"#)
                .unwrap();

        let json = serde_json::to_string(&input).unwrap();
        assert_eq!(parse(&json).unwrap(), input);
    }

    #[test]
    fn a_dialect_on_an_input_not_declared_as_csv_is_rejected() {
        for format in [r#", "format": "json""#, r#", "format": "auto""#, ""] {
            let error = parse(&format!(
                r#"{{"source": "a.csv", "mapping": "m.json5"{format}, "dialect": {{"delimiter": ";"}}}}"#
            ))
            .unwrap_err();
            assert!(error.to_string().contains("must declare 'format: \"csv\"'"), "{error}");
        }
    }

    #[test]
    fn an_invalid_dialect_member_is_rejected() {
        let error = parse(r#"{"source": "a.csv", "mapping": "m.json5", "format": "csv", "dialect": {"delimiter": ";;"}}"#).unwrap_err();
        assert!(error.to_string().contains("';;' is not a single ASCII character"), "{error}");
    }

    #[test]
    fn the_conflicting_binding_error_is_typed() {
        let raw = ManifestInputRaw {
            source: Input::Local(PathBuf::from("a.kml")),
            mapping: Some(PathBuf::from("m.json5")),
            mappings: Some(vec![CollectionMapping::new(CollectionName::from("A"), PathBuf::from("a.json5"))]),
            format: None,
            dialect: None,
            context: None,
            schema: None,
            vars: None,
            sensorthings: None,
            headers: RequestHeaders::default(),
        };
        assert!(matches!(ManifestInput::try_from(raw), Err(ManifestError::ConflictingMappingBinding)));
    }

    fn remote_input() -> ManifestInput {
        ManifestInput::builder()
            .source(Input::Remote(MaskedUrl::plain(Url::parse("https://api.example/records").unwrap())))
            .mapping_binding(MappingBinding::Single {
                mapping: PathBuf::from("record.json5"),
            })
            .build()
    }

    fn api_key_headers() -> RequestHeaders {
        RequestHeaders::new(vec![RequestHeader::new("X-Api-Key", "secret-key").unwrap()])
    }

    #[test]
    fn a_remote_input_reads_its_headers_in_order() {
        let input = parse(r#"{"source": "https://api.example/records", "mapping": "m.json5", "headers": {"Authorization": "Apikey k", "X-Client-Name": "c"}}"#)
            .unwrap();

        let headers: Vec<_> = input
            .headers()
            .iter()
            .map(|header| (header.name().as_str(), header.value().to_str().unwrap()))
            .collect();
        assert_eq!(headers, vec![("authorization", "Apikey k"), ("x-client-name", "c")]);
    }

    #[test]
    fn an_input_without_headers_carries_an_empty_set() {
        let input = parse(r#"{"source": "https://api.example/records", "mapping": "m.json5"}"#).unwrap();

        assert!(input.headers().is_empty());
    }

    #[test]
    fn headers_on_a_local_source_are_rejected_without_echoing_the_value() {
        let error = parse(r#"{"source": "data/a.csv", "mapping": "m.json5", "headers": {"X-Api-Key": "secret-key"}}"#).unwrap_err();

        assert!(
            error.to_string().contains("'data/a.csv' is a local file, so it cannot declare 'headers'"),
            "{error}"
        );
        assert!(!error.to_string().contains("secret-key"), "{error}");
    }

    #[test]
    fn headers_on_a_file_url_source_are_rejected() {
        let error = parse(r#"{"source": "file:///tmp/a.csv", "mapping": "m.json5", "headers": {"X-Api-Key": "k"}}"#).unwrap_err();

        assert!(error.to_string().contains("is a local file"), "{error}");
    }

    #[test]
    fn an_empty_headers_map_on_a_local_source_is_accepted() {
        let input = parse(r#"{"source": "data/a.csv", "mapping": "m.json5", "headers": {}}"#).unwrap();

        assert!(input.headers().is_empty());
    }

    #[test]
    fn an_invalid_header_name_is_rejected() {
        let error = parse(r#"{"source": "https://api.example/records", "mapping": "m.json5", "headers": {"bad name": "k"}}"#).unwrap_err();

        assert!(error.to_string().contains("invalid request header name: bad name"), "{error}");
    }

    #[test]
    fn input_headers_round_trip_through_serialization() {
        let input = parse(r#"{"source": "https://api.example/records", "mapping": "m.json5", "headers": {"X-Api-Key": "k"}}"#).unwrap();

        let json = serde_json::to_string(&input).unwrap();
        assert!(json.contains(r#""headers":{"x-api-key":"k"}"#), "{json}");
        assert_eq!(parse(&json).unwrap(), input);
    }

    #[test]
    fn an_input_without_headers_serializes_no_headers_field() {
        let json = serde_json::to_string(&remote_input()).unwrap();

        assert!(!json.contains("headers"), "{json}");
    }

    #[test]
    fn attaching_headers_to_a_remote_input_keeps_them() {
        let input = remote_input().with_headers(api_key_headers()).unwrap();

        assert_eq!(input.headers(), &api_key_headers());
    }

    #[test]
    fn attaching_headers_to_a_local_input_is_a_typed_error() {
        let input = ManifestInput::builder()
            .source(Input::Local(PathBuf::from("data/a.csv")))
            .mapping_binding(MappingBinding::Single {
                mapping: PathBuf::from("m.json5"),
            })
            .build();

        let error = input.with_headers(api_key_headers()).unwrap_err();

        assert!(matches!(error, ManifestError::HeadersOnLocalSource { path } if path.as_path() == Path::new("data/a.csv")));
    }

    #[test]
    fn attaching_no_headers_to_a_local_input_is_accepted() {
        let input = ManifestInput::builder()
            .source(Input::Local(PathBuf::from("data/a.csv")))
            .mapping_binding(MappingBinding::Single {
                mapping: PathBuf::from("m.json5"),
            })
            .build();

        assert!(input.with_headers(RequestHeaders::default()).unwrap().headers().is_empty());
    }

    #[test]
    fn the_debug_output_of_an_input_never_contains_a_header_value() {
        let input = remote_input().with_headers(api_key_headers()).unwrap();

        let rendered = format!("{input:?}");
        assert!(rendered.contains("x-api-key"), "{rendered}");
        assert!(!rendered.contains("secret-key"), "{rendered}");
    }
}
