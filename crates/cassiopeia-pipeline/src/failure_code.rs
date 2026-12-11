use crate::{error::PipelineError, local_context_error::LocalContextError, stages::coded_error::CodedError};
use cassiopeia_collector::error::CollectorError;
use cassiopeia_diagnostic::code::{
    broker_code::BrokerCode,
    collect_code::CollectCode,
    context_code::ContextCode,
    diagnostic_code::DiagnosticCode,
    ingest_code::IngestCode,
    run_code::RunCode,
    schema_code::SchemaCode,
};
use cassiopeia_ingestor::error::IngestorError;
use cassiopeia_ngsi_ld::entity::context_document_error::ContextDocumentError;
use cassiopeia_profiler::error::ProfilerError;
use cassiopeia_validator::error::ValidatorError;
use cassiopeia_writer::error::WriterError;

/// The code a fatal pipeline failure is published under.
///
/// This is where the workspace's error types meet the diagnostic vocabulary. Every match is
/// exhaustive, so a new failure variant is a compile error here rather than a failure that quietly
/// reports under the wrong name.
impl From<&PipelineError> for DiagnosticCode {
    fn from(error: &PipelineError) -> DiagnosticCode {
        match error {
            PipelineError::Collector(error) => collector_code(error),
            PipelineError::Profiler(error) => profiler_code(error).into(),
            PipelineError::Ingestor(error) => ingestor_code(error).into(),
            // A resolution failure is the composition's, not one stage's: the fragment resolver and
            // its two backing stores fail as one subsystem.
            PipelineError::Resolver(_) | PipelineError::EntityStore(_) | PipelineError::RelationshipStore(_) => RunCode::ResolutionFailed.into(),
            PipelineError::Expander(error) => error.code(),
            PipelineError::Extraction(error) => error.code().into(),
            PipelineError::Transformation(error) => error.code().into(),
            PipelineError::Writer(error) => writer_code(error),
            PipelineError::Validation(error) => validator_code(error).into(),
            PipelineError::ValidationSchemaMissing { .. } => SchemaCode::Absent.into(),
            PipelineError::SchemaFetch { .. } => SchemaCode::FetchFailed.into(),
            PipelineError::SeriesRequiresTemporalOperation
            | PipelineError::SnapshotNeedsSeries { .. }
            | PipelineError::RemoteReadNeedsSeries { .. }
            | PipelineError::ScheduledStateReadIntoTemporal { .. } => RunCode::Misconfigured.into(),
            PipelineError::Cursor(_) | PipelineError::NgsiV2Cursor(_) => RunCode::CursorUnusable.into(),
            PipelineError::LocalContext(error) => local_context_code(error).into(),
            // A mapping whose `valueType` declarations cannot be checked cannot be used either.
            PipelineError::Mapping(_) | PipelineError::ValueTypeExpander(_) => RunCode::MappingUnusable.into(),
            PipelineError::StagePanic { .. } => RunCode::StagePanic.into(),
            // No source of the cycle can be collected without the folder its downloads go into.
            PipelineError::ScratchFolder { .. } => IngestCode::SourceUnavailable.into(),
        }
    }
}

/// Why a source could not be collected.
///
/// A body larger than an input may read keeps a code of its own, since the input's `maxBodySize`
/// is what changes it, where every other failure leaves the source as unread as a refused download.
const fn collector_code(error: &CollectorError) -> DiagnosticCode {
    match error {
        CollectorError::BodyTooLarge { .. } => DiagnosticCode::Collect(CollectCode::BodyTooLarge),
        CollectorError::ChannelClosed => DiagnosticCode::Ingest(IngestCode::StreamClosed),
        // A stopped run, an incremental read without its cursor, a redirect that is not followed, a
        // link that loops or leaves the server, a page that is no collection or no page of entities, a
        // broker that forwards queries or cannot list its registrations, and a tenancy header that
        // cannot be written all leave the source as unread as a refused download does. No run lists a
        // broker's entity types, so a list of them that cannot be read or paged is classed with the
        // broker's other unreadable answers.
        CollectorError::ClientInit { .. }
        | CollectorError::Http { .. }
        | CollectorError::HttpStatus { .. }
        | CollectorError::BodyUnstored { .. }
        | CollectorError::RetryAfterTooLong { .. }
        | CollectorError::RedirectRefused { .. }
        | CollectorError::Io { .. }
        | CollectorError::SnapshotHeaderTooLong { .. }
        | CollectorError::Interrupted { .. }
        | CollectorError::CursorWithheld { .. }
        | CollectorError::LinkLoop { .. }
        | CollectorError::NextLink { .. }
        | CollectorError::PageUnreadable { .. }
        | CollectorError::NgsiV2Page { .. }
        | CollectorError::BrokerForwards { .. }
        | CollectorError::RegistrationsUnlisted { .. }
        | CollectorError::RegistrationsUnreadable { .. }
        | CollectorError::NgsiV2TypesUnreadable { .. }
        | CollectorError::NgsiV2TypesUnpaged { .. }
        | CollectorError::TenancyHeader { .. }
        | CollectorError::InvalidFileExtension { .. } => DiagnosticCode::Ingest(IngestCode::SourceUnavailable),
    }
}

/// Why a payload could not be profiled or routed.
const fn profiler_code(error: &ProfilerError) -> IngestCode {
    match error {
        ProfilerError::Profiling(_) => IngestCode::FormatUndetected,
        ProfilerError::ChannelClosed => IngestCode::StreamClosed,
        ProfilerError::NoRoute { .. } => IngestCode::Unroutable,
    }
}

/// Why a payload's records could not be read.
const fn ingestor_code(error: &IngestorError) -> IngestCode {
    match error {
        IngestorError::ChannelClosed => IngestCode::StreamClosed,
        IngestorError::CannotBeStreamedTwice
        | IngestorError::Io { .. }
        | IngestorError::Csv(_)
        | IngestorError::GeoJson(_)
        | IngestorError::GeoPackage(_)
        | IngestorError::Grib(_)
        | IngestorError::Json(_)
        | IngestorError::Kml(_)
        | IngestorError::NetCdf(_)
        | IngestorError::NgsiV2(_)
        | IngestorError::SensorThings(_)
        | IngestorError::Shapefile(_)
        | IngestorError::Xml(_) => IngestCode::RecordsUnreadable,
    }
}

/// Why the destination could not accept the run's entities.
///
/// A broker failure keeps its own broker code so the reason table names the same thing the live
/// diagnostics did; a file-side failure is the output's, with no more specific subsystem to name.
fn writer_code(error: &WriterError) -> DiagnosticCode {
    match error {
        WriterError::BrokerRequest { .. } => BrokerCode::TransportFailed.into(),
        WriterError::BrokerRejectedBatch { .. } => BrokerCode::BatchRejected.into(),
        WriterError::BrokerRetryAfterTooLong { .. } => BrokerCode::RetryAfterTooLong.into(),
        WriterError::BrokerOpaqueStatus { .. } => BrokerCode::BatchRejectedOpaque.into(),
        WriterError::BrokerRedirected { .. } => BrokerCode::BatchRedirected.into(),
        WriterError::BrokerMultiStatusUnreadable { .. } => BrokerCode::BatchUnreadable.into(),
        WriterError::BrokerBatchUnaccounted { .. } => BrokerCode::BatchUnaccounted.into(),
        WriterError::BrokerEntityDropped { .. } => BrokerCode::EntityDropped.into(),
        WriterError::BrokerWorkerPoolGone { .. } => BrokerCode::WorkerPoolGone.into(),
        WriterError::BrokerWorkerPanicked { .. } => BrokerCode::WorkerPanicked.into(),
        WriterError::BrokerDeliveryFailed { .. } => BrokerCode::DeliveryFailed.into(),
        WriterError::AtomicSpool(_) => BrokerCode::SpoolFailed.into(),
        WriterError::SimdSerialization { .. } => BrokerCode::SerializationFailed.into(),
        WriterError::ClientInit(_) | WriterError::InvalidBrokerUrl { .. } | WriterError::Io(_) => RunCode::OutputFailed.into(),
    }
}

/// Why a local `@context` file could not be attached.
const fn local_context_code(error: &LocalContextError) -> ContextCode {
    match error {
        LocalContextError::Unreadable { .. } => ContextCode::FileUnreadable,
        LocalContextError::Unusable {
            source: ContextDocumentError::Unparsable(_),
            ..
        } => ContextCode::FileUnparsable,
        LocalContextError::Unusable {
            source: ContextDocumentError::ContextMemberMissing | ContextDocumentError::Invalid(_) | ContextDocumentError::RemoteNotAbsolute { .. },
            ..
        } => ContextCode::ContextUnreadable,
    }
}

/// Why a schema check could not be completed.
const fn validator_code(error: &ValidatorError) -> SchemaCode {
    match error {
        ValidatorError::ValidationFailed { .. } => SchemaCode::Nonconformant,
        ValidatorError::Io(_)
        | ValidatorError::SchemaFileIsNull { .. }
        | ValidatorError::ParseSchemaFile { .. }
        | ValidatorError::CompileValidator { .. }
        | ValidatorError::SerializeEntity { .. }
        | ValidatorError::SerializeEvaluation { .. }
        | ValidatorError::MissingDiagnostics { .. }
        | ValidatorError::CustomSchemaMissing { .. } => SchemaCode::Unusable,
    }
}

#[cfg(test)]
mod tests {
    use crate::{error::PipelineError, pipeline_stage::PipelineStage};
    use cassiopeia_collector::{
        error::CollectorError,
        oversize::{Oversize, RaiseMaximum},
    };
    use cassiopeia_common::{collection::CollectionName, format::DataFormat, masked_url::MaskedUrl, max_body_size::MaxBodySize};
    use cassiopeia_cursor_store::store_error::StoreError;
    use cassiopeia_diagnostic::code::{
        collect_code::CollectCode,
        diagnostic_code::DiagnosticCode,
        expander_code::ExpanderCode,
        ingest_code::IngestCode,
        run_code::RunCode,
        schema_code::SchemaCode,
    };
    use cassiopeia_expander::error::ExpanderError;
    use cassiopeia_ir::payload_origin::PayloadOrigin;
    use cassiopeia_ngsi_ld::entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use cassiopeia_ngsi_v2::{json_kind::JsonKind, request::registrations_answer::RegistrationsDefect};
    use cassiopeia_ngsi_v2_cursor::cursor_store_error::NgsiV2CursorError;
    use cassiopeia_profiler::error::ProfilerError;
    use cassiopeia_validator::schema_location::SchemaLocation;
    use pretty_assertions::assert_eq;
    use std::{path::PathBuf, sync::Arc};
    use url::Url;

    #[test]
    fn a_broker_that_forwards_or_whose_registrations_cannot_be_read_is_an_unavailable_source() {
        let registrations = || Box::new(Url::parse("https://h.example/v2/registrations?limit=1").unwrap());
        let unreadable = || CollectorError::RegistrationsUnreadable {
            url: registrations(),
            defect: RegistrationsDefect::NotAnArray { found: JsonKind::Object },
        };
        let failures = [
            CollectorError::BrokerForwards { url: registrations() },
            CollectorError::RegistrationsUnlisted {
                url: registrations(),
                reason: Box::new(unreadable()),
            },
            unreadable(),
        ];

        for failure in failures {
            let error = PipelineError::Collector(failure);

            assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Ingest(IngestCode::SourceUnavailable), "{error}");
        }
    }

    #[test]
    fn a_body_larger_than_an_input_may_read_keeps_a_code_of_its_own() {
        let error = PipelineError::Collector(CollectorError::BodyTooLarge {
            url: Box::new(MaskedUrl::plain(Url::parse("https://data.example/feed").unwrap())),
            maximum: MaxBodySize::default(),
            oversize: Oversize::Counted(4_294_967_296),
            advice: RaiseMaximum,
        });

        assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Collect(CollectCode::BodyTooLarge));
        assert_eq!(
            error.to_string(),
            "'https://data.example/feed' is larger than the 4GiB an input may read: it went on past 4294967296 bytes"
        );
    }

    #[test]
    fn an_ngsi_v2_cursor_that_cannot_be_used_is_an_unusable_cursor() {
        let error = PipelineError::NgsiV2Cursor(NgsiV2CursorError::Store(StoreError::InUse {
            cursor: "madrid-air".parse().unwrap(),
        }));

        assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Run(RunCode::CursorUnusable));
    }

    #[test]
    fn a_stage_panic_is_a_run_failure() {
        let error = PipelineError::StagePanic { stage: PipelineStage::Writer };

        assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Run(RunCode::StagePanic));
    }

    #[test]
    fn an_unroutable_payload_names_its_file_and_is_an_ingest_failure() {
        let error = PipelineError::Profiler(ProfilerError::NoRoute {
            format: DataFormat::Csv,
            origin: PayloadOrigin::File(PathBuf::from("/data/stations.csv")),
        });

        assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Ingest(IngestCode::Unroutable));
        assert!(error.to_string().contains("/data/stations.csv"));
    }

    #[test]
    fn an_unroutable_in_memory_payload_says_so_rather_than_naming_a_path() {
        let error = PipelineError::Profiler(ProfilerError::NoRoute {
            format: DataFormat::Csv,
            origin: PayloadOrigin::Memory,
        });

        assert!(error.to_string().contains("in-memory"));
    }

    #[test]
    fn an_expansion_failure_keeps_its_own_reason() {
        let error = PipelineError::Expander(ExpanderError::UnmatchedCollection(CollectionName::from("Camera")));

        assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Expander(ExpanderCode::CollectionUnmatched));
    }

    #[test]
    fn a_missing_schema_under_strict_validation_is_an_absent_schema() {
        let error = PipelineError::ValidationSchemaMissing {
            entity_id: "urn:ngsi-ld:Sensor:1".parse::<NgsiLdUri>().unwrap(),
            entity_type: NameBuf::new("Sensor").unwrap().into(),
            schema: Arc::new(SchemaLocation::Folder(PathBuf::from("/schemas/Sensor.json"))),
        };

        assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Schema(SchemaCode::Absent));
    }
}
