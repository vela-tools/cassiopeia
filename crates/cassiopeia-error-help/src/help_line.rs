//! The line under a fatal error that tells a person where to ask for help, chosen by what failed.

use cassiopeia_contact::contact_points::{DISCUSSIONS, mailbox_address};
use cassiopeia_diagnostic::code::{
    broker_code::BrokerCode,
    catalog_code::CatalogCode,
    collect_code::CollectCode,
    context_code::ContextCode,
    diagnostic_code::DiagnosticCode,
    expander_code::ExpanderCode,
    extractor_code::ExtractorCode,
    geometry_code::GeometryCode,
    ingest_code::IngestCode,
    mapping_code::MappingCode,
    resolver_code::ResolverCode,
    run_code::RunCode,
    schema_code::SchemaCode,
    transform_code::TransformCode,
};
use derive_more::Display;

/// The line under a fatal error that tells a person where to ask for help.
///
/// There is one line per kind of failure, and it never rotates: a person who runs the same failing
/// command again reads the same words, so a changed line never suggests a changed error. A link is
/// never followed directly by punctuation, so terminal link detection and copy-paste never take in a
/// stray full stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
pub enum HelpLine {
    /// A failure of what the run was given: a mapping, a schema, a source, a setting.
    #[display("Stuck on {_0}? Ask at {DISCUSSIONS} and paste this error, or write privately to {}", mailbox_address())]
    Input(DiagnosticCode),
    /// A failure at a server the run talks to: a Context Broker, a source's server, the schema
    /// catalog.
    #[display(
        "If {_0} looks like Cassiopeia's fault rather than the server's, tell us at {DISCUSSIONS} which server and version you use, or write privately to {}",
        mailbox_address()
    )]
    Remote(DiagnosticCode),
}

impl HelpLine {
    /// The help line under a fatal error reported under `code`.
    ///
    /// `None` for a panic: the crash report printed at the panic already says where to send it, and
    /// a second pointer under the error would only repeat it.
    #[must_use]
    pub const fn for_code(code: DiagnosticCode) -> Option<HelpLine> {
        let side = match code {
            DiagnosticCode::Broker(broker) => broker_side(broker),
            DiagnosticCode::Catalog(catalog) => Some(catalog_side(catalog)),
            DiagnosticCode::Collect(collect) => Some(collect_side(collect)),
            DiagnosticCode::Context(context) => Some(context_side(context)),
            DiagnosticCode::Expander(expander) => Some(expander_side(expander)),
            DiagnosticCode::Extractor(extractor) => Some(extractor_side(extractor)),
            DiagnosticCode::Geometry(geometry) => Some(geometry_side(geometry)),
            DiagnosticCode::Ingest(ingest) => Some(ingest_side(ingest)),
            DiagnosticCode::Mapping(mapping) => Some(mapping_side(mapping)),
            DiagnosticCode::Resolver(resolver) => Some(resolver_side(resolver)),
            DiagnosticCode::Run(run) => run_side(run),
            DiagnosticCode::Schema(schema) => Some(schema_side(schema)),
            DiagnosticCode::Transform(transform) => Some(transform_side(transform)),
        };
        match side {
            Some(Side::Input) => Some(HelpLine::Input(code)),
            Some(Side::Remote) => Some(HelpLine::Remote(code)),
            None => None,
        }
    }
}

/// Whose side a failure is on, which picks the help line under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// What the run was given: a mapping, a schema, a source, a setting.
    Input,
    /// A server the run talks to: a Context Broker, a source's server, the schema catalog.
    Remote,
}

/// Whose side a broker failure is on, or `None` for a worker panic.
const fn broker_side(code: BrokerCode) -> Option<Side> {
    match code {
        BrokerCode::EntityRejected
        | BrokerCode::BatchRejected
        | BrokerCode::BatchRejectedOpaque
        | BrokerCode::BatchRedirected
        | BrokerCode::BatchUnreadable
        | BrokerCode::BatchUnaccounted
        | BrokerCode::PayloadTooLarge
        | BrokerCode::RetriesExhausted
        | BrokerCode::RetryAfterTooLong
        | BrokerCode::TransportFailed
        | BrokerCode::EntityDropped
        | BrokerCode::DeliveryFailed => Some(Side::Remote),
        BrokerCode::SerializationFailed | BrokerCode::WorkerPoolGone | BrokerCode::SpoolFailed | BrokerCode::TenantHeaderInvalid => Some(Side::Input),
        BrokerCode::WorkerPanicked => None,
    }
}

/// A catalog failure is the catalog server's.
const fn catalog_side(code: CatalogCode) -> Side {
    match code {
        CatalogCode::SchemaDownloadFailed | CatalogCode::SchemaDownloadIncomplete => Side::Remote,
    }
}

/// Whose side a collect failure is on.
const fn collect_side(code: CollectCode) -> Side {
    match code {
        CollectCode::DatastreamsMissing | CollectCode::FeaturesOfInterestUnserved | CollectCode::EntitiesUndated | CollectCode::ServicePathsUnreported => {
            Side::Remote
        }
        CollectCode::LimitReached
        | CollectCode::RangeEmpty
        | CollectCode::MultiDatastreamsUnread
        | CollectCode::CursorSelectionChanged
        | CollectCode::BodyTooLarge => Side::Input,
    }
}

/// A context failure is the input's.
const fn context_side(code: ContextCode) -> Side {
    match code {
        ContextCode::ModelIdInvalid
        | ContextCode::StoreUnavailable
        | ContextCode::LookupFailed
        | ContextCode::FileUnreadable
        | ContextCode::FileUnparsable
        | ContextCode::ContextUnreadable
        | ContextCode::LinkHeaderInvalid
        | ContextCode::LinkDeliveryUnsupported => Side::Input,
    }
}

/// An expander failure is the input's.
const fn expander_side(code: ExpanderCode) -> Side {
    match code {
        ExpanderCode::IdAbsent
        | ExpanderCode::IdUnresolvable
        | ExpanderCode::ScopeUnresolvable
        | ExpanderCode::ScopeUnreadable
        | ExpanderCode::ExpiresAtUnreadable
        | ExpanderCode::ExpiresAtUnresolvable
        | ExpanderCode::RelationshipUnresolvable
        | ExpanderCode::CollectionUnmatched
        | ExpanderCode::CollectionMissing
        | ExpanderCode::IdNotAUri
        | ExpanderCode::UriValueNotText
        | ExpanderCode::ObjectNotAUri
        | ExpanderCode::EachUnresolvable => Side::Input,
    }
}

/// An extractor failure is the input's.
const fn extractor_side(code: ExtractorCode) -> Side {
    match code {
        ExtractorCode::TemplateUnresolvable
        | ExtractorCode::RecursionLimitExceeded
        | ExtractorCode::TimestampUnreadable
        | ExtractorCode::NullDropped
        | ExtractorCode::JsonPayloadMisshapen
        | ExtractorCode::IriUnreadable
        | ExtractorCode::UrnUnreadable
        | ExtractorCode::LanguageMapMisshapen
        | ExtractorCode::JsonTextUnreadable
        | ExtractorCode::ObjectMisshapen
        | ExtractorCode::GeometryUnreadable
        | ExtractorCode::BooleanUnreadable
        | ExtractorCode::NumberUnreadable
        | ExtractorCode::ValueOnlyNull
        | ExtractorCode::DatasetIdNotAUri
        | ExtractorCode::VocabUnreadable
        | ExtractorCode::UriValueNotText
        | ExtractorCode::DatasetIdDuplicate
        | ExtractorCode::DatasetIdHasComma => Side::Input,
    }
}

/// A geometry failure is the input's.
const fn geometry_side(code: GeometryCode) -> Side {
    match code {
        GeometryCode::CollectionInadmissible
        | GeometryCode::Uncoercible
        | GeometryCode::AmbiguousMultiGeometry
        | GeometryCode::StrategyNotApplicable
        | GeometryCode::Unbuildable
        | GeometryCode::ShortPosition
        | GeometryCode::ShortLineString
        | GeometryCode::ShortRing
        | GeometryCode::UnclosedRing
        | GeometryCode::EmptyGeometry
        | GeometryCode::MixedCollection
        | GeometryCode::CoordinatesOutOfRange => Side::Input,
    }
}

/// An ingest failure is the input's.
const fn ingest_side(code: IngestCode) -> Side {
    match code {
        IngestCode::ColumnsRenamed
        | IngestCode::RowsMisshapen
        | IngestCode::TableUnreadable
        | IngestCode::DatesNonexistent
        | IngestCode::VariablesSkipped
        | IngestCode::SubgroupsUnread
        | IngestCode::ElementsUnassigned
        | IngestCode::CrsAssumed
        | IngestCode::ReadingsRenamed
        | IngestCode::LocationsUnreadable
        | IngestCode::FeaturesOfInterestUnreadable
        | IngestCode::PhenomenonTimesUnreadable
        | IngestCode::MultiResultsUnreadable
        | IngestCode::HistoricalLocationsUnreadable
        | IngestCode::EntitiesMisshapen
        | IngestCode::SourceUnavailable
        | IngestCode::FormatUndetected
        | IngestCode::Unroutable
        | IngestCode::StreamClosed
        | IngestCode::RecordsUnreadable => Side::Input,
    }
}

/// A mapping failure is the input's.
const fn mapping_side(code: MappingCode) -> Side {
    match code {
        MappingCode::V4UnknownKey | MappingCode::V4KeyWithoutEffect | MappingCode::FormatDeprecated => Side::Input,
    }
}

/// A resolver failure is the input's.
const fn resolver_side(code: ResolverCode) -> Side {
    match code {
        ResolverCode::RecordsMerged | ResolverCode::TypesJoined => Side::Input,
    }
}

/// Whose side a run failure is on, or `None` for a stage panic.
const fn run_side(code: RunCode) -> Option<Side> {
    match code {
        RunCode::Failed
        | RunCode::CycleFailed
        | RunCode::CycleRetrying
        | RunCode::MappingUnusable
        | RunCode::ResolutionFailed
        | RunCode::OutputFailed
        | RunCode::ReportUnwritable
        | RunCode::LogUnwritable
        | RunCode::Misconfigured
        | RunCode::CursorUnusable => Some(Side::Input),
        RunCode::StagePanic => None,
    }
}

/// Whose side a schema failure is on.
const fn schema_side(code: SchemaCode) -> Side {
    match code {
        SchemaCode::FetchFailed => Side::Remote,
        SchemaCode::Nonconformant | SchemaCode::Absent | SchemaCode::Unusable => Side::Input,
    }
}

/// A transform failure is the input's.
const fn transform_side(code: TransformCode) -> Side {
    match code {
        TransformCode::EntityUnbuildable | TransformCode::ObservedAtUnreadable | TransformCode::ExpiresAtUnreadable | TransformCode::UnitCodeUnknown => {
            Side::Input
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::help_line::HelpLine;
    use cassiopeia_contact::contact_points::{DISCUSSIONS, mailbox_address};
    use cassiopeia_diagnostic::code::{
        broker_code::BrokerCode,
        catalog_code::CatalogCode,
        collect_code::CollectCode,
        diagnostic_code::DiagnosticCode,
        ingest_code::IngestCode,
        run_code::RunCode,
        schema_code::SchemaCode,
    };
    use pretty_assertions::assert_eq;

    const PANICS: [DiagnosticCode; 2] = [DiagnosticCode::Run(RunCode::StagePanic), DiagnosticCode::Broker(BrokerCode::WorkerPanicked)];

    /// Every line some code is helped by, rendered, with the code it names.
    fn rendered() -> impl Iterator<Item = (DiagnosticCode, String)> {
        DiagnosticCode::all().filter_map(|code| HelpLine::for_code(code).map(|line| (code, line.to_string())))
    }

    #[test]
    fn every_code_but_a_panic_has_a_help_line() {
        for code in DiagnosticCode::all().filter(|code| !PANICS.contains(code)) {
            assert!(HelpLine::for_code(code).is_some(), "{code} has no help line");
        }
    }

    #[test]
    fn a_panic_has_no_help_line_because_the_crash_report_already_names_where_to_send_it() {
        for code in PANICS {
            assert_eq!(HelpLine::for_code(code), None, "{code}");
        }
    }

    #[test]
    fn a_failure_of_what_the_run_was_given_points_to_the_input_line() {
        for code in [
            DiagnosticCode::Run(RunCode::MappingUnusable),
            DiagnosticCode::Run(RunCode::Misconfigured),
            DiagnosticCode::Schema(SchemaCode::Nonconformant),
            DiagnosticCode::Ingest(IngestCode::SourceUnavailable),
            DiagnosticCode::Collect(CollectCode::BodyTooLarge),
            DiagnosticCode::Broker(BrokerCode::TenantHeaderInvalid),
        ] {
            assert_eq!(HelpLine::for_code(code), Some(HelpLine::Input(code)), "{code}");
        }
    }

    #[test]
    fn a_failure_at_a_server_points_to_the_remote_line() {
        for code in [
            DiagnosticCode::Broker(BrokerCode::EntityRejected),
            DiagnosticCode::Broker(BrokerCode::TransportFailed),
            DiagnosticCode::Catalog(CatalogCode::SchemaDownloadFailed),
            DiagnosticCode::Collect(CollectCode::DatastreamsMissing),
            DiagnosticCode::Schema(SchemaCode::FetchFailed),
        ] {
            assert_eq!(HelpLine::for_code(code), Some(HelpLine::Remote(code)), "{code}");
        }
    }

    #[test]
    fn the_input_line_reads_as_written() {
        assert_eq!(
            HelpLine::Input(DiagnosticCode::Run(RunCode::MappingUnusable)).to_string(),
            format!(
                "Stuck on run-mapping-unusable? Ask at {DISCUSSIONS} and paste this error, or write privately to {}",
                mailbox_address()
            )
        );
    }

    #[test]
    fn the_remote_line_reads_as_written() {
        assert_eq!(
            HelpLine::Remote(DiagnosticCode::Broker(BrokerCode::EntityRejected)).to_string(),
            format!(
                "If broker-entity-rejected looks like Cassiopeia's fault rather than the server's, tell us at {DISCUSSIONS} which server and version you use, or write privately to {}",
                mailbox_address()
            )
        );
    }

    #[test]
    fn every_line_names_its_code_the_discussions_and_the_mailbox_exactly_once() {
        let discussions = DISCUSSIONS.to_string();
        for (code, text) in rendered() {
            let code = code.to_string();
            for named in [code.as_str(), discussions.as_str(), mailbox_address().as_str()] {
                assert_eq!(text.matches(named).count(), 1, "{text} names {named}");
            }
        }
    }

    #[test]
    fn no_link_in_a_line_is_followed_by_punctuation() {
        let discussions = DISCUSSIONS.to_string();
        for (_, text) in rendered() {
            for link in [discussions.as_str(), mailbox_address().as_str()] {
                let next = text.split_once(link).and_then(|(_, after)| after.chars().next());
                assert!(matches!(next, None | Some(' ')), "{text} has {next:?} after {link}");
            }
        }
    }

    #[test]
    fn no_line_shows_the_mailto_scheme_an_exclamation_mark_a_line_break_or_a_non_ascii_character() {
        for (_, text) in rendered() {
            assert!(!text.contains("mailto:"), "{text}");
            assert!(!text.contains('!'), "{text}");
            assert!(!text.contains('\n'), "{text}");
            assert!(text.is_ascii(), "{text}");
        }
    }
}
