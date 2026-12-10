use cassiopeia_collector::error::CollectorError;
use cassiopeia_data_profiler::error::DataProfilerError;
use cassiopeia_feedback_notice::error::StateFileError;
use cassiopeia_manifest::error::ManifestError;
use cassiopeia_mapping_v4::migration::migration_error::MigrationError;
use cassiopeia_ngsi_ld::data_model::DataModel;
use cassiopeia_ngsi_v2::{entity::entity_type::EntityType, snapshot::error::SnapshotError};
use cassiopeia_ngsi_v2_cursor::cursor_store_error::NgsiV2CursorError;
use cassiopeia_ngsi_v2_scaffold::error::ScaffoldError;
use cassiopeia_sensorthings::offered_readings::error::OfferedReadingError;
use cassiopeia_sensorthings_cursor::cursor_store_error::CursorStoreError;
use cassiopeia_smart_data_models::{error::SdmError, schema_id::SchemaIdError};
use cassiopeia_time_point::time_point::TimePoint;
use cassiopeia_tui::error::TuiError;
use std::{io, path::PathBuf, result, str::Utf8Error};
use strum::Display;
use thiserror::Error;
use toml::ser;

/// Which file operation failed, named in a file-operation error message.
#[derive(Debug, Display)]
pub enum IoAction {
    /// Opening a file.
    Open,
    /// Creating a file or a folder.
    Create,
    /// Reading a file.
    Read,
    /// Writing a file.
    Write,
}

/// A failure raised by one of the CLI command handlers.
#[derive(Debug, Error)]
pub enum CliError {
    /// A file or a folder could not be opened, created, read or written.
    #[error("Failed to {action} file at '{}'", path.display())]
    FileOperation {
        /// Why the operation failed.
        source: io::Error,
        /// The file or folder.
        path: PathBuf,
        /// The operation.
        action: IoAction,
    },

    /// A command that never overwrites found the file it would write.
    #[error("File already exists: {}", path.display())]
    FileAlreadyExists {
        /// The file.
        path: PathBuf,
    },

    /// A mapping to format is no `.json5` file.
    #[error("Wrong mapping file extension, expected .json5: {}", path.display())]
    WrongMappingFileExtension {
        /// The mapping.
        path: PathBuf,
    },

    /// A mapping to format is no JSON5 document.
    #[error("Failed to parse document for formatting: {}", path.display())]
    ParseDocumentForFormatting {
        /// Why it is none.
        source: json5format::Error,
        /// The mapping.
        path: PathBuf,
    },

    /// A mapping could not be formatted.
    #[error("Failed to format document")]
    FormatDocument(#[source] json5format::Error),

    /// A formatted mapping could not be turned into text.
    #[error("Failed to convert document to UTF-8")]
    ConvertDocumentToUtf8(#[source] json5format::Error),

    /// A formatted mapping is no UTF-8 text.
    #[error("Failed to parse document as UTF-8")]
    ParseDocumentAsUtf8(#[source] Utf8Error),

    /// The path of a mapping to format names no file.
    #[error("Failed to get filename from document")]
    GetFilenameFromDocument,

    /// A mapping to convert is no JSON5 document.
    #[error("Failed to deserialize JSON5 mapping: {}", path.display())]
    DeserializeMappingJson5 {
        /// Why it is none.
        source: serde_json5::Error,
        /// The mapping.
        path: PathBuf,
    },

    /// A converted mapping could not be written as JSON.
    #[error("Failed to serialize JSON mapping: {}", path.display())]
    SerializeMappingJson {
        /// Why it could not.
        source: serde_json::Error,
        /// The mapping.
        path: PathBuf,
    },

    /// A mapping a command names does not exist.
    #[error("Mapping not found at '{}'", path.display())]
    MappingNotFound {
        /// The mapping.
        path: PathBuf,
    },

    /// A mapping cannot be migrated to mapping format v5.
    #[error("Failed to migrate the mapping at '{}' to mapping format v5", path.display())]
    MigrateMapping {
        /// The mapping.
        path: PathBuf,
        /// Why it cannot be migrated, boxed so this variant does not enlarge every `Result` carrying
        /// the error.
        source: Box<MigrationError>,
    },

    /// A manifest naming the mappings to migrate cannot be read.
    #[error("Failed to read the manifest at '{}'", path.display())]
    ReadManifest {
        /// The manifest.
        path: PathBuf,
        /// Why it cannot be read.
        source: ManifestError,
    },

    /// A schema a command names does not exist.
    #[error("Schema file not found at '{}'", path.display())]
    SchemaFileNotFound {
        /// The schema.
        path: PathBuf,
    },

    /// The catalog holds no schema of a data model.
    #[error("The catalog holds no schema for the data model '{model}'")]
    SchemaNotFound {
        /// The data model.
        model: DataModel,
    },

    /// A schema is no JSON document.
    #[error("Failed to deserialize schema: {}", path.display())]
    DeserializeSchema {
        /// Why it is none.
        source: serde_json::Error,
        /// The schema.
        path: PathBuf,
    },

    /// A dereferenced schema could not be written as JSON.
    #[error("Failed to serialize schema")]
    SerializeSchema(#[source] serde_json::Error),

    /// A detected CSV dialect could not be written as a manifest's dialect.
    #[error("Failed to write the detected CSV dialect as a manifest dialect")]
    SerializeDialect(#[source] serde_json::Error),

    /// The default configuration could not be written as TOML.
    #[error("Failed to serialize the default configuration")]
    SerializeConfig(#[source] ser::Error),

    /// The runtime a download runs on could not be started.
    #[error("Failed to start the download runtime")]
    AsyncRuntime(#[source] io::Error),

    /// The Smart Data Models catalog could not be read, written or downloaded.
    #[error("A Smart Data Models operation failed")]
    Sdm(#[from] SdmError),

    /// A schema identifier is not one the catalog can store.
    #[error("The schema identifier is not valid")]
    SchemaId(#[from] SchemaIdError),

    /// The terminal interface failed.
    #[error("The terminal interface failed")]
    Tui(#[from] TuiError),

    /// The data profiler failed.
    #[error("The data profiler failed")]
    Profiler(#[from] DataProfilerError),

    /// Reading a SensorThings server or an NGSI-v2 broker failed, as a run's read of it would.
    #[error(transparent)]
    RemoteRead(#[from] CollectorError),

    /// A SensorThings server served a Datastream that names no reading.
    #[error(transparent)]
    OfferedReading(#[from] OfferedReadingError),

    /// A cursor of an incremental SensorThings read could not be listed, opened, read or reset.
    #[error(transparent)]
    Cursor(#[from] CursorStoreError),

    /// A cursor of an incremental NGSI-v2 read could not be listed, opened, read or reset.
    #[error(transparent)]
    NgsiV2Cursor(#[from] NgsiV2CursorError),

    /// The feedback notice state could not be read or written.
    #[error(transparent)]
    FeedbackState(#[from] StateFileError),

    /// A cursor reset, of any kind of input, names a target after the moment of the reset.
    #[error("`--to {to}` is after now, and a cursor reset to it would skip everything before it")]
    ResetTargetAfterNow {
        /// The target, as the reset named it.
        to: TimePoint,
    },

    /// An NGSI-v2 snapshot could not be read.
    #[error("Failed to read the NGSI-v2 snapshot at '{}'", path.display())]
    Snapshot {
        /// The snapshot.
        path: PathBuf,
        /// Why it could not be read.
        source: SnapshotError,
    },

    /// `--type` names a type the snapshot holds no entity of: silent success with no file would
    /// hide a typo.
    #[error("The snapshot holds no entity of the type `{entity_type}` that --type names")]
    TypeNotInSnapshot {
        /// The type, as `--type` names it.
        entity_type: EntityType,
    },

    /// `--type` names a type the broker's listing of its entity types does not name, in the tenant and
    /// the service paths read: it is refused before any entity is asked for.
    #[error("The broker lists no entity type `{entity_type}` that --type names")]
    TypeNotListed {
        /// The type, as `--type` names it.
        entity_type: EntityType,
    },

    /// The rules could not write a mapping of an entity type that loads as printed.
    #[error("Failed to scaffold a mapping")]
    Scaffold(#[from] ScaffoldError),
}

/// The result of a CLI command handler.
pub type Result<T, E = CliError> = result::Result<T, E>;

#[cfg(test)]
mod tests {
    use crate::error::IoAction;
    use pretty_assertions::assert_eq;

    #[test]
    fn io_actions_render_as_their_verb() {
        assert_eq!(IoAction::Open.to_string(), "Open");
        assert_eq!(IoAction::Create.to_string(), "Create");
        assert_eq!(IoAction::Read.to_string(), "Read");
        assert_eq!(IoAction::Write.to_string(), "Write");
    }
}
