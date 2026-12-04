use crate::stages::{coded_error::CodedError, error_context::ErrorContext};
use cassiopeia_diagnostic::{code::diagnostic_code::DiagnosticCode, context_field::ContextField, diagnostic_builder::from_error, severity::Severity};
use cassiopeia_reporter::reporter::DiagnosticSink;
use indexmap::IndexMap;
use std::{error::Error, hash::Hash, num::NonZeroU64};

/// What distinguishes one skipped-record reason from another.
///
/// The code alone is too coarse: two template failures on different attributes are different
/// problems, and the error itself cannot be the key, because these errors transitively wrap
/// `TemplateError`, `serde_json::Error`, `urn_rs::Error` and `io::Error`, none of which are `Hash`
/// or `Eq`. The rendered headline is what is both distinguishing and comparable. The headline does
/// not always name the defining fact, as a rejected scope does not name the entity template that
/// declares it, so the fact is part of the key too: two failures the reporter keeps apart are never
/// folded into one here.
#[derive(Debug, Eq, Hash, PartialEq)]
struct SkipReason<C> {
    /// Which reason this is.
    code: C,
    /// The failure as it renders.
    headline: Box<str>,
    /// The fact that tells the failure from another of its code, reported as defining context.
    defining: Option<ContextField>,
}

/// One distinct reason and how often it occurred.
struct SkippedGroup<E> {
    /// The first failure of this kind, kept whole so its `source()` chain survives to the report.
    first: E,
    /// How many records this reason skipped.
    occurrences: NonZeroU64,
}

/// The records one batch could not process, or for the expander the entities of its records it could
/// not write, grouped by why.
///
/// The map is an [`IndexMap`] so a run over the same source reports its reasons in the same order
/// every time. There is no lock: all three stages that use this walk their batch's results
/// sequentially on one thread, so a shared map would be paying for concurrency that is not there.
pub(crate) struct SkippedRecords<C, E> {
    groups: IndexMap<SkipReason<C>, SkippedGroup<E>>,
}

impl<C, E> SkippedRecords<C, E>
where
    C: Copy + Eq + Hash + Into<DiagnosticCode>,
    E: CodedError<Code = C> + ErrorContext + Error,
{
    /// Opens an empty sink.
    pub(crate) fn new() -> SkippedRecords<C, E> {
        SkippedRecords { groups: IndexMap::new() }
    }

    /// Records one skipped record, counting a repeat of a reason already seen.
    pub(crate) fn record(&mut self, error: E) {
        let reason = SkipReason {
            code: error.code(),
            headline: error.to_string().into_boxed_str(),
            defining: error.defining_context(),
        };
        match self.groups.get_mut(&reason) {
            Some(group) => group.occurrences = group.occurrences.saturating_add(1),
            None => {
                self.groups.insert(
                    reason,
                    SkippedGroup {
                        first: error,
                        occurrences: NonZeroU64::MIN,
                    },
                );
            }
        }
    }

    /// How many records were skipped in total.
    pub(crate) fn total(&self) -> u64 {
        self.groups.values().fold(0, |total, group| total.saturating_add(group.occurrences.get()))
    }

    /// Whether nothing was skipped, which is the common case for a batch.
    pub(crate) fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// Reports one diagnostic per distinct reason, each carrying its own occurrence count.
    ///
    /// The first failure is reported unrendered so the chain walk reaches whatever it wrapped, such
    /// as an `io::Error`'s operating-system reason or a template's own parse failure: detail a plain
    /// occurrence count alone would not carry. The fact that tells a failure from another of its
    /// code, such as its collection, is attached as defining context, since the reporter collapses
    /// diagnostics by identity and the headline is no part of it.
    pub(crate) fn report(self, sink: &dyn DiagnosticSink, severity: Severity) {
        for (reason, group) in self.groups {
            let diagnostic = from_error(severity, reason.code.into(), &group.first);
            sink.report(&diagnostic.with_optional_context(reason.defining).with_occurrences(group.occurrences).build());
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{stages::skipped_records::SkippedRecords, test_reporter::RecordingReporter};
    use cassiopeia_common::collection::CollectionName;
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, expander_code::ExpanderCode},
        context_field::ContextField,
        diagnostic::Diagnostic,
        entity_template_name::EntityTemplateName,
        reason::Sighting,
        reason_tally::ReasonTally,
        severity::Severity,
    };
    use cassiopeia_expander::{error::ExpanderError, id_error::IdError, scope_error::ScopeError};
    use cassiopeia_mapping::{
        document::entity_label::EntityLabel,
        template::{TemplateSource, template_namespaces::TemplateNamespaces, template_origin::TemplateOrigin},
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::entity::{entity_types::EntityTypes, error::NgsiLdError, name::NameBuf};
    use cassiopeia_reporter::{backend::noop::NoopReporter, reporter::DiagnosticSink};
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    /// Passes on each distinct diagnostic once, by the identity the deduplicating reporter collapses
    /// diagnostics by, and drops its repeats.
    struct DistinctDiagnostics {
        tally: ReasonTally,
        kept: RecordingReporter,
    }

    impl DistinctDiagnostics {
        fn new() -> DistinctDiagnostics {
            DistinctDiagnostics {
                tally: ReasonTally::new(),
                kept: RecordingReporter::new(),
            }
        }
    }

    impl DiagnosticSink for DistinctDiagnostics {
        fn report(&self, diagnostic: &Diagnostic) {
            match self.tally.record(diagnostic) {
                Sighting::First => self.kept.report(diagnostic),
                Sighting::Repeat => {}
            }
        }
    }

    fn absent_id(label: &str) -> ExpanderError {
        ExpanderError::Id(IdError::Absent {
            entity_type: EntityTypes::from(NameBuf::new("Model").unwrap()),
            label: EntityLabel::new(label).unwrap(),
            namespaces: TemplateNamespaces::Entities,
        })
    }

    fn records() -> SkippedRecords<DiagnosticCode, ExpanderError> {
        SkippedRecords::new()
    }

    #[test]
    fn a_fresh_sink_holds_nothing() {
        assert!(records().is_empty());
        assert_eq!(records().total(), 0);
    }

    #[test]
    fn repeats_of_one_reason_are_counted_rather_than_listed() {
        let mut skipped = records();
        skipped.record(ExpanderError::CollectionMissing);
        skipped.record(ExpanderError::CollectionMissing);
        skipped.record(ExpanderError::UnmatchedCollection(CollectionName::from("Camera")));

        assert_eq!(skipped.total(), 3);
        assert_eq!(skipped.groups.len(), 2);
    }

    #[test]
    fn two_failures_of_one_code_but_different_text_are_distinct_reasons() {
        let mut skipped = records();
        skipped.record(ExpanderError::UnmatchedCollection(CollectionName::from("Camera")));
        skipped.record(ExpanderError::UnmatchedCollection(CollectionName::from("Flowcount")));

        assert_eq!(skipped.groups.len(), 2);
        assert!(
            skipped
                .groups
                .keys()
                .all(|reason| reason.code == DiagnosticCode::Expander(ExpanderCode::CollectionUnmatched))
        );
    }

    #[test]
    fn reporting_an_empty_sink_says_nothing() {
        records().report(&NoopReporter::new(), Severity::Warning);
    }

    #[test]
    fn one_reason_is_reported_once_however_many_records_it_skipped() {
        let sink = RecordingReporter::new();
        let mut skipped = records();
        for _ in 0..7 {
            skipped.record(ExpanderError::CollectionMissing);
        }

        skipped.report(&sink, Severity::Warning);

        let reported = sink.diagnostics();
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].occurrences, 7);
        assert_eq!(reported[0].code, DiagnosticCode::Expander(ExpanderCode::CollectionMissing));
        assert!(reported[0].headline.contains("without a source collection"));
    }

    #[test]
    fn two_distinct_reasons_are_two_diagnostics() {
        let sink = RecordingReporter::new();
        let mut skipped = records();
        skipped.record(ExpanderError::CollectionMissing);
        skipped.record(ExpanderError::UnmatchedCollection(CollectionName::from("Camera")));
        skipped.record(ExpanderError::UnmatchedCollection(CollectionName::from("Camera")));

        skipped.report(&sink, Severity::Warning);

        let reported = sink.diagnostics();
        assert_eq!(reported.len(), 2);
        assert_eq!(reported[0].occurrences, 1);
        assert_eq!(reported[1].occurrences, 2);
        assert!(reported[1].headline.contains("Camera"));
    }

    #[test]
    fn an_unmatched_collection_is_reported_with_its_name_as_defining_context() {
        let sink = RecordingReporter::new();
        let mut skipped = records();
        skipped.record(ExpanderError::UnmatchedCollection(CollectionName::from("Camera")));
        skipped.record(ExpanderError::UnmatchedCollection(CollectionName::from("Flowcount")));

        skipped.report(&sink, Severity::Warning);

        let reported = sink.diagnostics();
        assert_eq!(reported[0].defining, [ContextField::Collection(CollectionName::from("Camera"))]);
        assert_eq!(reported[1].defining, [ContextField::Collection(CollectionName::from("Flowcount"))]);
    }

    #[test]
    fn a_failure_that_names_no_collection_has_no_defining_context() {
        let sink = RecordingReporter::new();
        let mut skipped = records();
        skipped.record(ExpanderError::CollectionMissing);

        skipped.report(&sink, Severity::Warning);

        assert_eq!(sink.diagnostics()[0].defining, []);
    }

    #[test]
    fn two_unmatched_collections_stay_two_diagnostics_after_deduplication() {
        let sink = DistinctDiagnostics::new();
        let mut skipped = records();
        skipped.record(ExpanderError::UnmatchedCollection(CollectionName::from("Camera")));
        skipped.record(ExpanderError::UnmatchedCollection(CollectionName::from("Flowcount")));

        skipped.report(&sink, Severity::Warning);

        let reported = sink.kept.diagnostics();
        assert_eq!(reported.len(), 2);
        assert_eq!(reported[0].defining, [ContextField::Collection(CollectionName::from("Camera"))]);
        assert_eq!(reported[1].defining, [ContextField::Collection(CollectionName::from("Flowcount"))]);
    }

    #[test]
    fn two_entity_templates_with_an_absent_id_stay_two_diagnostics_after_deduplication() {
        let sink = DistinctDiagnostics::new();
        let mut skipped = records();
        skipped.record(absent_id("station"));
        skipped.record(absent_id("sensor"));

        skipped.report(&sink, Severity::Warning);

        let reported = sink.kept.diagnostics();
        assert_eq!(reported.len(), 2);
        assert_eq!(reported[0].defining, [ContextField::EntityTemplate(EntityTemplateName::new("station"))]);
        assert_eq!(reported[1].defining, [ContextField::EntityTemplate(EntityTemplateName::new("sensor"))]);
    }

    /// The NGSI-LD Null, which no written entity can carry as its scope, resolved by the scope
    /// template `{{ entity.servicePath }}` of the entity template `label`.
    fn illegal_scope(label: &str) -> ExpanderError {
        let location = TemplateLocation::in_entity(Arc::from(Path::new("m.json5")), Arc::new(EntityLabel::new(label).unwrap()), TemplateSite::Scope);
        ExpanderError::Scope(ScopeError::Invalid {
            origin: Box::new(TemplateOrigin::new(TemplateSource::new("{{ entity.servicePath }}"), location)),
            rejected: Box::from("urn:ngsi-ld:null"),
            source: NgsiLdError::NullScope,
        })
    }

    #[test]
    fn two_entity_templates_rejecting_one_scope_by_one_template_stay_two_diagnostics_after_deduplication() {
        let sink = DistinctDiagnostics::new();
        let mut skipped = records();
        skipped.record(illegal_scope("station"));
        skipped.record(illegal_scope("sensor"));

        skipped.report(&sink, Severity::Warning);

        let reported = sink.kept.diagnostics();
        assert_eq!(reported.len(), 2);
        assert_eq!(reported[0].defining, [ContextField::EntityTemplate(EntityTemplateName::new("station"))]);
        assert_eq!(reported[1].defining, [ContextField::EntityTemplate(EntityTemplateName::new("sensor"))]);
    }
}
