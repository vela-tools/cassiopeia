use crate::code::{
    broker_code::BrokerCode,
    catalog_code::CatalogCode,
    collect_code::CollectCode,
    context_code::ContextCode,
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
use derive_more::{Display, From};
use strum::{EnumCount, EnumDiscriminants, EnumIter, EnumMessage, IntoEnumIterator};

/// The stable, machine-readable name of why something failed.
///
/// A code is a subsystem plus a reason within it, and it renders as one kebab-case token
/// (`broker-entity-rejected`, `schema-nonconformant`), so the run summary's reason table, a log line,
/// and a support conversation all name a failure the same way. The sum is closed: a new reason is a
/// new variant of exactly one subsystem enum, never a free-form string.
///
/// Each variant's doc comment, and each reason's, is published: the diagnostic codes reference is
/// rendered from them, so they are written for the person who reads the code in a report.
#[derive(Clone, Copy, Debug, Display, EnumDiscriminants, Eq, From, Hash, Ord, PartialEq, PartialOrd)]
#[strum_discriminants(
    name(Subsystem),
    derive(strum::Display, EnumIter, EnumMessage),
    strum(serialize_all = "kebab-case"),
    doc = "The subsystem a [`DiagnosticCode`] belongs to, which renders as the first part of its token: `broker` in `broker-entity-rejected`."
)]
pub enum DiagnosticCode {
    /// A delivery to a Context Broker.
    #[display("broker-{_0}")]
    Broker(BrokerCode),
    /// A Smart Data Models catalog operation.
    #[display("catalog-{_0}")]
    Catalog(CatalogCode),
    /// Collecting a source from a server.
    #[display("collect-{_0}")]
    Collect(CollectCode),
    /// Resolving or delivering the `@context`.
    #[display("context-{_0}")]
    Context(ContextCode),
    /// Expanding a record into fragments.
    #[display("expander-{_0}")]
    Expander(ExpanderCode),
    /// Extracting an entity's attribute values.
    #[display("extractor-{_0}")]
    Extractor(ExtractorCode),
    /// Admitting or converting a geometry.
    #[display("geometry-{_0}")]
    Geometry(GeometryCode),
    /// Bringing a source into the pipeline as records.
    #[display("ingest-{_0}")]
    Ingest(IngestCode),
    /// Loading a mapping document.
    #[display("mapping-{_0}")]
    Mapping(MappingCode),
    /// Merging records into entities.
    #[display("resolver-{_0}")]
    Resolver(ResolverCode),
    /// The run or one of its scheduled cycles.
    #[display("run-{_0}")]
    Run(RunCode),
    /// Checking an entity against its JSON Schema.
    #[display("schema-{_0}")]
    Schema(SchemaCode),
    /// Building an entity's NGSI-LD form.
    #[display("transform-{_0}")]
    Transform(TransformCode),
}

/// How many distinct codes the vocabulary holds.
pub const DIAGNOSTIC_CODE_COUNT: usize = BrokerCode::COUNT
    + CatalogCode::COUNT
    + CollectCode::COUNT
    + ContextCode::COUNT
    + ExpanderCode::COUNT
    + ExtractorCode::COUNT
    + GeometryCode::COUNT
    + IngestCode::COUNT
    + MappingCode::COUNT
    + ResolverCode::COUNT
    + RunCode::COUNT
    + SchemaCode::COUNT
    + TransformCode::COUNT;

impl DiagnosticCode {
    /// Every code the vocabulary defines, in subsystem order.
    pub fn all() -> impl Iterator<Item = DiagnosticCode> {
        BrokerCode::iter()
            .map(DiagnosticCode::Broker)
            .chain(CatalogCode::iter().map(DiagnosticCode::Catalog))
            .chain(CollectCode::iter().map(DiagnosticCode::Collect))
            .chain(ContextCode::iter().map(DiagnosticCode::Context))
            .chain(ExpanderCode::iter().map(DiagnosticCode::Expander))
            .chain(ExtractorCode::iter().map(DiagnosticCode::Extractor))
            .chain(GeometryCode::iter().map(DiagnosticCode::Geometry))
            .chain(IngestCode::iter().map(DiagnosticCode::Ingest))
            .chain(MappingCode::iter().map(DiagnosticCode::Mapping))
            .chain(ResolverCode::iter().map(DiagnosticCode::Resolver))
            .chain(RunCode::iter().map(DiagnosticCode::Run))
            .chain(SchemaCode::iter().map(DiagnosticCode::Schema))
            .chain(TransformCode::iter().map(DiagnosticCode::Transform))
    }

    /// What this code means: the doc comment of its reason, one line of source text per line.
    ///
    /// `None` only for a reason written without one, which a test of this module rules out.
    #[must_use]
    pub fn documentation(self) -> Option<&'static str> {
        match self {
            DiagnosticCode::Broker(code) => code.get_documentation(),
            DiagnosticCode::Catalog(code) => code.get_documentation(),
            DiagnosticCode::Collect(code) => code.get_documentation(),
            DiagnosticCode::Context(code) => code.get_documentation(),
            DiagnosticCode::Expander(code) => code.get_documentation(),
            DiagnosticCode::Extractor(code) => code.get_documentation(),
            DiagnosticCode::Geometry(code) => code.get_documentation(),
            DiagnosticCode::Ingest(code) => code.get_documentation(),
            DiagnosticCode::Mapping(code) => code.get_documentation(),
            DiagnosticCode::Resolver(code) => code.get_documentation(),
            DiagnosticCode::Run(code) => code.get_documentation(),
            DiagnosticCode::Schema(code) => code.get_documentation(),
            DiagnosticCode::Transform(code) => code.get_documentation(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::code::{
        broker_code::BrokerCode,
        collect_code::CollectCode,
        diagnostic_code::{DIAGNOSTIC_CODE_COUNT, DiagnosticCode, Subsystem},
        schema_code::SchemaCode,
    };
    use pretty_assertions::assert_eq;
    use std::collections::HashSet;
    use strum::{EnumMessage, IntoEnumIterator};

    #[test]
    fn every_code_has_documentation() {
        for code in DiagnosticCode::all() {
            assert!(code.documentation().is_some_and(|text| !text.trim().is_empty()), "{code} has no doc comment");
        }
    }

    #[test]
    fn every_subsystem_has_documentation() {
        for subsystem in Subsystem::iter() {
            assert!(
                subsystem.get_documentation().is_some_and(|text| !text.trim().is_empty()),
                "{subsystem} has no doc comment"
            );
        }
    }

    #[test]
    fn the_documentation_of_a_code_is_the_doc_comment_of_its_reason() {
        assert_eq!(
            DiagnosticCode::Schema(SchemaCode::Nonconformant).documentation(),
            Some("The entity did not conform to the schema its type is checked against.")
        );
    }

    #[test]
    fn the_documentation_of_a_subsystem_is_the_doc_comment_of_its_variant() {
        assert_eq!(Subsystem::Broker.get_documentation(), Some("A delivery to a Context Broker."));
    }

    #[test]
    fn every_code_token_starts_with_its_subsystem() {
        for code in DiagnosticCode::all() {
            let prefix = format!("{}-", Subsystem::from(code));
            assert!(code.to_string().starts_with(&prefix), "{code} does not start with {prefix}");
        }
    }

    #[test]
    fn every_code_renders_a_distinct_kebab_case_token() {
        let tokens: HashSet<String> = DiagnosticCode::all().map(|code| code.to_string()).collect();

        assert_eq!(tokens.len(), DIAGNOSTIC_CODE_COUNT);
        assert!(tokens.iter().all(|token| {
            token
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-')
        }));
    }

    #[test]
    fn the_documented_codes_render_exactly_as_published() {
        assert_eq!(DiagnosticCode::Broker(BrokerCode::EntityRejected).to_string(), "broker-entity-rejected");
        assert_eq!(DiagnosticCode::Schema(SchemaCode::Nonconformant).to_string(), "schema-nonconformant");
        assert_eq!(DiagnosticCode::Collect(CollectCode::LimitReached).to_string(), "collect-limit-reached");
        assert_eq!(DiagnosticCode::Collect(CollectCode::RangeEmpty).to_string(), "collect-range-empty");
        assert_eq!(
            DiagnosticCode::Collect(CollectCode::DatastreamsMissing).to_string(),
            "collect-datastreams-missing"
        );
        assert_eq!(
            DiagnosticCode::Collect(CollectCode::FeaturesOfInterestUnserved).to_string(),
            "collect-features-of-interest-unserved"
        );
        assert_eq!(DiagnosticCode::Collect(CollectCode::BodyTooLarge).to_string(), "collect-body-too-large");
    }

    #[test]
    fn codes_order_by_subsystem_then_by_reason() {
        let mut codes = vec![
            DiagnosticCode::Schema(SchemaCode::Absent),
            DiagnosticCode::Broker(BrokerCode::BatchRejected),
            DiagnosticCode::Schema(SchemaCode::Nonconformant),
        ];
        codes.sort_unstable();

        assert_eq!(
            codes,
            vec![
                DiagnosticCode::Broker(BrokerCode::BatchRejected),
                DiagnosticCode::Schema(SchemaCode::Nonconformant),
                DiagnosticCode::Schema(SchemaCode::Absent),
            ]
        );
    }
}
