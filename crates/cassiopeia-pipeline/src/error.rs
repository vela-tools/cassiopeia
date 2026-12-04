use crate::{local_context_error::LocalContextError, pipeline_stage::PipelineStage, state_read::StateRead};
use cassiopeia_collector::error::CollectorError;
use cassiopeia_common::input::Input;
use cassiopeia_expander::error::ExpanderError;
use cassiopeia_extractor::error::ExtractionError;
use cassiopeia_ingestor::error::IngestorError;
use cassiopeia_mapping::error::MappingError;
use cassiopeia_ngsi_ld::entity::{entity_types::EntityTypes, ngsi_ld_uri::NgsiLdUri};
use cassiopeia_ngsi_v2_cursor::cursor_store_error::NgsiV2CursorError;
use cassiopeia_profiler::error::ProfilerError;
use cassiopeia_resolver::{entity_store::error::EntityStoreError, error::ResolverError, relationship_store::error::RelationshipStoreError};
use cassiopeia_sensorthings::{read_kind::ReadKind, service_root::ServiceRoot};
use cassiopeia_sensorthings_cursor::cursor_store_error::CursorStoreError;
use cassiopeia_transformer::error::TransformationError;
use cassiopeia_validator::{error::ValidatorError, schema_location::SchemaLocation};
use cassiopeia_value_type_expansion::error::ExpansionError;
use cassiopeia_writer::error::WriterError;
use std::{io, path::PathBuf, result, sync::Arc};
use thiserror::Error;
use url::Url;

/// A failure that aborts a pipeline run.
///
/// Each stage's own error is carried typed through a `#[from]` variant; the remaining variants cover
/// failures that belong to the composition itself: a mapping that will not load, a worker thread
/// that panicked, or the resolver sink reporting it could not finish.
///
/// The passthrough variants are `transparent`: a wrapper that both prefixes the inner message and
/// chains to the inner error prints that message twice, once as the headline and once as its own
/// first cause. Which stage failed is what the diagnostic *code* says, so the message does not have
/// to repeat it.
#[derive(Debug, Error)]
pub enum PipelineError {
    /// A source could not be collected.
    #[error(transparent)]
    Collector(#[from] CollectorError),

    /// A payload's format could not be profiled or routed.
    #[error(transparent)]
    Profiler(#[from] ProfilerError),

    /// A payload could not be ingested into records.
    #[error(transparent)]
    Ingestor(#[from] IngestorError),

    /// A fragment could not be resolved.
    #[error(transparent)]
    Resolver(#[from] ResolverError),

    /// The entity store failed.
    #[error(transparent)]
    EntityStore(#[from] EntityStoreError),

    /// The relationship store failed.
    #[error(transparent)]
    RelationshipStore(#[from] RelationshipStoreError),

    /// A record could not be expanded into fragments.
    #[error(transparent)]
    Expander(#[from] ExpanderError),

    /// An entity's attributes could not be extracted.
    #[error(transparent)]
    Extraction(#[from] ExtractionError),

    /// An entity could not be transformed into NGSI-LD.
    #[error(transparent)]
    Transformation(#[from] TransformationError),

    /// An entity could not be written to the destination.
    #[error(transparent)]
    Writer(#[from] WriterError),

    /// An entity failed schema validation, or its schema was broken, under a fail-fast mode.
    #[error(transparent)]
    Validation(#[from] ValidatorError),

    /// A schema an entity is checked against had no file under the strict validation mode, which
    /// forbids made-up data models.
    #[error("No schema found for entity {entity_id} of type '{entity_type}' under strict validation: {} does not exist", schema.phrase())]
    ValidationSchemaMissing {
        /// The entity whose schema was absent.
        entity_id: NgsiLdUri,
        /// Its type.
        entity_type: EntityTypes,
        /// The schema that was absent, shared with the check that found it absent.
        schema: Arc<SchemaLocation>,
    },

    /// A series temporal representation was configured against a Context Broker whose operation is not
    /// `temporal`. A folded `EntityTemporal` only belongs at the broker's `/temporal/entities`
    /// endpoint (ETSI GS CIM 009 v1.9.1 clause 5.6.11).
    #[error("output.temporal.representation \"series\" against a Context Broker requires operation \"temporal\"")]
    SeriesRequiresTemporalOperation,

    /// A SensorThings snapshot of a range or incremental read, one record per Observation, was given
    /// to a run without series output, which would keep one reading of each Thing (ETSI GS CIM 009
    /// v1.9.1 clause 5.2.20).
    #[error(
        "The SensorThings snapshot `{snapshot}` holds a `{read}` read, one record per Observation, so it is read only into series output, set by output.temporal.representation: \"series\" or --temporal-representation series: current-state output would keep one reading of each Thing"
    )]
    SnapshotNeedsSeries {
        /// The read the snapshot's header states.
        read: ReadKind,
        /// The snapshot. Boxed so this variant does not enlarge every `Result` in the crate past the
        /// large-error threshold.
        snapshot: Box<Input>,
    },

    /// A SensorThings input reads one record per Observation, as a range read does, in a run without
    /// series output, which would keep one reading of each Thing (ETSI GS CIM 009 v1.9.1 clause
    /// 5.2.20).
    #[error(
        "The SensorThings input `{root}` makes a `{read}` read, one record per Observation, so it runs only into series output, set by output.temporal.representation: \"series\" or --temporal-representation series: current-state output would keep one reading of each Thing"
    )]
    RemoteReadNeedsSeries {
        /// The read the input makes.
        read: ReadKind,
        /// The service root of the input. Boxed so this variant does not enlarge every `Result` in
        /// the crate past the large-error threshold.
        root: Box<ServiceRoot>,
    },

    /// A scheduled run reads the state of everything a server holds into a broker's temporal API,
    /// where every cycle would store each unchanged value again: a SensorThings `latest` read, or an
    /// NGSI-v2 `current` read.
    #[error(
        "The input `{server}` makes a `{read}` read on a schedule into the temporal API: every cycle would send everything it reads again, and the temporal API would store each unchanged value once more. Write with operation \"upsert\", or run without a schedule"
    )]
    ScheduledStateReadIntoTemporal {
        /// The server the input reads: a SensorThings service root or an NGSI-v2 API root. Boxed so
        /// this variant does not enlarge every `Result` in the crate past the large-error threshold.
        server: Box<Url>,
        /// The read the input makes.
        read: StateRead,
    },

    /// The cursor store of a SensorThings input could not be opened when the run was built, or its
    /// positions could not be read before a cycle or committed after one.
    #[error(transparent)]
    Cursor(#[from] CursorStoreError),

    /// The cursor store of an NGSI-v2 input could not be opened when the run was built, or its
    /// position could not be read before a cycle or committed after one.
    #[error(transparent)]
    NgsiV2Cursor(#[from] NgsiV2CursorError),

    /// A remote custom validation schema could not be fetched at run setup.
    #[error("Failed to fetch the custom validation schema from '{url}'")]
    SchemaFetch {
        /// The URL that could not be fetched.
        url: Url,
        /// The underlying HTTP or I/O failure from the download helper. Boxed so this variant does
        /// not enlarge every `Result` in the crate past the large-error threshold.
        #[source]
        source: Box<CollectorError>,
    },

    /// A local `@context` file the run asked for could not be attached.
    #[error(transparent)]
    LocalContext(#[from] LocalContextError),

    /// A mapping file could not be read, parsed, or have its templates compiled, or declares a
    /// `valueType` that disagrees with its attribute.
    #[error(transparent)]
    Mapping(#[from] MappingError),

    /// The expander every declared `valueType` is checked through could not be set up.
    #[error("The valueType declarations cannot be checked")]
    ValueTypeExpander(#[source] ExpansionError),

    /// The scratch folder an attempt at a cycle downloads its sources into could not be created.
    #[error("The scratch folder of the cycle could not be created in '{}'", folder.display())]
    ScratchFolder {
        /// The temporary folder the scratch folder was to be created in.
        folder: PathBuf,
        /// The operating-system failure.
        #[source]
        source: io::Error,
    },

    /// A stage's worker thread panicked, so the run cannot continue.
    #[error("The {stage} stage panicked")]
    StagePanic {
        /// The stage whose worker thread panicked.
        stage: PipelineStage,
    },
}

/// The result type used across the pipeline crate.
pub type Result<T, E = PipelineError> = result::Result<T, E>;
