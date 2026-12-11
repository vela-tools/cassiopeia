use cassiopeia_common::{
    collection::CollectionName,
    error::io::IoError,
    format::DataFormat,
    input::Input,
    masked_url::MaskedUrl,
    max_body_size::MaxBodySizeError,
};
use cassiopeia_cursor_store::cursor_name::CursorName;
use cassiopeia_json_lines::write_error::WriteError;
use cassiopeia_ngsi_v2::{api_root::ApiRootError, tenancy::tenancy_header::TenancyHeader};
use cassiopeia_sensorthings::{read_kind::ReadKind, service_root::ServiceRootError};
use std::{path::PathBuf, result, string::FromUtf8Error};
use thiserror::Error;

/// Failures raised while reading, validating, or writing a manifest document.
#[derive(Debug, Error)]
pub enum ManifestError {
    /// A filesystem operation on the manifest failed.
    #[error(transparent)]
    Io(#[from] IoError),

    /// The manifest document could not be parsed as JSON5.
    #[error("Failed to parse the manifest at '{}'", path.display())]
    Parse {
        /// The path of the manifest that failed to parse.
        path: PathBuf,
        /// The underlying JSON5 parse error.
        source: serde_json5::Error,
    },

    /// The manifest declared no inputs, so it describes no work.
    #[error("A manifest must declare at least one input")]
    NoInputs,

    /// An input set both `mapping` and `mappings`, so its routing is ambiguous.
    #[error("An input must declare either 'mapping' or 'mappings', not both")]
    ConflictingMappingBinding,

    /// An input set neither `mapping` nor `mappings`, so no mapping governs its records.
    #[error("An input must declare a 'mapping' or a 'mappings' list")]
    MissingMappingBinding,

    /// An input's `mappings` list was empty, so it routes no collection.
    #[error("An input's 'mappings' list must not be empty")]
    EmptyCollections,

    /// An input's `mappings` list bound the same collection label twice.
    #[error("The collection '{0}' is bound more than once in one input's 'mappings'")]
    DuplicateCollection(CollectionName),

    /// An input bound collections under a format that cannot pack several of them.
    #[error("The format '{0}' does not support multiple collections, so 'mappings' is not allowed")]
    CollectionsUnsupportedByFormat(DataFormat),

    /// An input stated a CSV dialect without declaring the CSV format, so the dialect may describe
    /// nothing the source holds.
    #[error("An input's 'dialect' describes a CSV source, so the input must declare 'format: \"csv\"'")]
    DialectWithoutCsvFormat,

    /// An input declared request headers on a local file source, which is read without any request
    /// to send them on.
    #[error("The input '{}' is a local file, so it cannot declare 'headers'; headers are sent only when fetching a URL", path.display())]
    HeadersOnLocalSource {
        /// The local path the input reads.
        path: PathBuf,
    },

    /// An input stated a `maxBodySize` on a local file source, which is read without any request
    /// whose body a maximum could bound.
    #[error("The input '{}' is a local file, so it cannot declare 'maxBodySize'; a body is counted only when fetching a URL", path.display())]
    MaxBodySizeOnLocalSource {
        /// The local path the input reads.
        path: PathBuf,
    },

    /// An input stated a `maxBodySize` that is no size.
    #[error("The input '{input}' sets 'maxBodySize' to {stated}, which is no size: {reason}")]
    MaxBodySizeUnreadable {
        /// The input's source. Boxed so a source does not enlarge every `Result` in the crate.
        input: Box<Input>,
        /// The value as the manifest states it, shown as JSON. Boxed so a value does not enlarge
        /// every `Result` in the crate.
        stated: Box<serde_json::Value>,
        /// Why the value is no size, named in the message, since a manifest that fails to load
        /// reports the message alone.
        reason: MaxBodySizeError,
    },

    /// An input stated `sensorthings` settings without declaring the SensorThings format, so the
    /// settings may describe nothing the source is.
    #[error("An input's 'sensorthings' settings describe a SensorThings server, so the input must declare 'format: \"sensorthings\"'")]
    SensorThingsSettingsWithoutFormat,

    /// A local SensorThings snapshot declared `sensorthings` settings, though a snapshot is read as it
    /// was collected.
    #[error("The input '{}' is a SensorThings snapshot file, which is read as it was collected, so it cannot declare 'sensorthings' settings", path.display())]
    SensorThingsSettingsOnSnapshot {
        /// The local path the input reads.
        path: PathBuf,
    },

    /// An input stated `ngsiV2` settings without declaring the NGSI-v2 format, so the settings may
    /// describe nothing the source is.
    #[error("The input '{input}' has 'ngsiV2' settings, which describe an NGSI-v2 broker, so it must declare 'format: \"ngsi-v2\"'")]
    NgsiV2SettingsWithoutFormat {
        /// The input's source. Boxed so a source does not enlarge every `Result` in the crate.
        input: Box<Input>,
    },

    /// A local NGSI-v2 snapshot declared `ngsiV2` settings, though a snapshot is read as it was
    /// collected.
    #[error("The input '{}' is an NGSI-v2 snapshot file, which is read as it was collected, so it cannot declare 'ngsiV2' settings", path.display())]
    NgsiV2SettingsOnSnapshot {
        /// The local path the input reads.
        path: PathBuf,
    },

    /// A remote NGSI-v2 input's source is no API root, which every request is built on.
    #[error("The NGSI-v2 input '{url}' is no API root: {reason}")]
    NotAnApiRoot {
        /// The source, masked. Boxed so a URL does not enlarge every `Result` in the crate.
        url: Box<MaskedUrl>,
        /// Why it is no API root, named in the message, since a manifest that fails to load reports
        /// the message alone.
        reason: ApiRootError,
    },

    /// A remote NGSI-v2 input's API root read a value from the environment.
    #[error(
        "The NGSI-v2 API root '{url}' reads the environment; credentials for a broker go in 'headers', so every URL a read requests, logs and writes stays free of them"
    )]
    ApiRootReadsEnvironment {
        /// The source, masked. Boxed so a URL does not enlarge every `Result` in the crate.
        url: Box<MaskedUrl>,
    },

    /// A remote NGSI-v2 input's `headers` name a header the read sends from its settings.
    #[error(
        "The NGSI-v2 input '{url}' names '{header}' in its 'headers', which a read sends from its 'ngsiV2' setting '{setting}': set '{setting}' there, so the snapshot and every record name it too",
        setting = header.setting()
    )]
    TenancyInHeaders {
        /// The source, masked. Boxed so a URL does not enlarge every `Result` in the crate.
        url: Box<MaskedUrl>,
        /// The header the input names.
        header: TenancyHeader,
    },

    /// A remote NGSI-v2 input names service paths so long that the header line of its snapshot
    /// would not end where a reader looks for it, so no cycle could write its snapshot.
    #[error("The NGSI-v2 input '{url}' names service paths too long for the header of its snapshot: {reason}")]
    NgsiV2SnapshotHeaderTooLong {
        /// The source, masked. Boxed so a URL does not enlarge every `Result` in the crate.
        url: Box<MaskedUrl>,
        /// Why the header could not be written.
        reason: WriteError,
    },

    /// A remote SensorThings input's source is no service root, which every request is built on.
    #[error("The SensorThings input '{url}' is no service root: {reason}")]
    NotAServiceRoot {
        /// The source, masked. Boxed so a URL does not enlarge every `Result` in the crate.
        url: Box<MaskedUrl>,
        /// Why it is no service root, named in the message, since a manifest that fails to load
        /// reports the message alone.
        reason: ServiceRootError,
    },

    /// A remote SensorThings input's service root read a value from the environment.
    #[error(
        "The SensorThings service root '{url}' reads the environment; credentials for a SensorThings server go in 'headers', so every URL a read requests, logs and writes stays free of them"
    )]
    ServiceRootReadsEnvironment {
        /// The source, masked. Boxed so a URL does not enlarge every `Result` in the crate.
        url: Box<MaskedUrl>,
    },

    /// A remote SensorThings input asked a latest read for the `HistoricalLocations` of its Things, which
    /// only a range or an incremental read reads.
    #[error(
        "The SensorThings input '{url}' sets 'historicalLocations: true' with 'read: \"latest\"'; only a range or an incremental read reads HistoricalLocations, because a latest record's 'location' already is its Thing's last known place"
    )]
    HistoricalLocationsOnLatestRead {
        /// The source, masked. Boxed so a URL does not enlarge every `Result` in the crate.
        url: Box<MaskedUrl>,
    },

    /// A remote SensorThings input asked a range or an incremental read to list Things, which only a
    /// latest read lists.
    #[error(
        "The SensorThings input '{url}' sets 'things' with 'read: {{ {read}: ... }}'; only a latest read lists Things, because a range or an incremental read gives one record per Observation, and a Thing without data streams has none"
    )]
    ThingsOnObservationRead {
        /// The source, masked. Boxed so a URL does not enlarge every `Result` in the crate.
        url: Box<MaskedUrl>,
        /// The read the input asked to list Things.
        read: ReadKind,
    },

    /// Two inputs read incrementally through one cursor, so each would move the positions the other
    /// resumes from.
    #[error("The cursor '{0}' is named by more than one input; each incremental input keeps its positions in a cursor of its own")]
    DuplicateCursor(CursorName),

    /// The output's destination settings could not be read: no known `target`, a missing setting,
    /// or a key neither the output nor its destination defines.
    #[error("The manifest's 'output' destination is invalid: {source}")]
    Destination {
        /// What serde objected to.
        source: serde_json::Error,
    },

    /// The manifest could not be serialized to JSON prior to formatting.
    #[error("Failed to serialize the manifest")]
    Serialize(#[from] serde_json::Error),

    /// The serialized manifest could not be rendered as formatted JSON5.
    ///
    /// `json5format::Error` does not implement `std::error::Error`, so it cannot be a `#[from]`
    /// source and is carried as its rendered message instead.
    #[error("Failed to format the manifest as JSON5: {message}")]
    Format {
        /// The rendered message from `json5format`.
        message: String,
    },

    /// The formatted JSON5 bytes were not valid UTF-8.
    #[error("The formatted manifest is not valid UTF-8")]
    Encoding(#[from] FromUtf8Error),
}

/// The result type every fallible manifest operation returns.
pub type Result<T, E = ManifestError> = result::Result<T, E>;

#[cfg(test)]
mod tests {
    use crate::error::ManifestError;
    use cassiopeia_common::error::io::{IoAction, IoError};
    use std::{io, path::PathBuf};

    #[test]
    fn an_io_failure_is_carried_transparently() {
        let error = ManifestError::from(IoError::FileOperation {
            source: io::Error::other("boom"),
            path: PathBuf::from("/manifests/run.json5"),
            action: IoAction::Read,
        });

        assert!(error.to_string().contains("/manifests/run.json5"));
    }

    #[test]
    fn a_serialize_failure_chains_from_a_serde_json_error() {
        let serde_error = serde_json::from_str::<serde_json::Value>("{ not json").unwrap_err();
        let error = ManifestError::from(serde_error);

        assert!(matches!(error, ManifestError::Serialize(_)));
    }

    #[test]
    fn the_no_inputs_error_names_the_requirement() {
        assert!(ManifestError::NoInputs.to_string().contains("at least one input"));
    }
}
