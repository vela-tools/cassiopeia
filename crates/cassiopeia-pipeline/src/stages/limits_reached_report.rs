use cassiopeia_collector::limit_reached::LimitReached;
use cassiopeia_common::input::Input;
use cassiopeia_diagnostic::{
    code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode},
    context_field::ContextField,
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};
use cassiopeia_reporter::reporter::DiagnosticSink;

/// The one-line summary: the source, the limit and its value, and what the read left unread, so a
/// reader can raise the limit or narrow the read.
fn headline(limit: &LimitReached) -> String {
    format!(
        "In `{}`, {} stopped the read before it collected all it was asked for, so this cycle carries on with what it collected; {}",
        limit.source(),
        limit.limit(),
        limit.unread()
    )
}

/// Names every collection limit that stopped a read in one warning each, and returns how many
/// warnings that was.
///
/// Each warning names the source the read was made from, so a limit reached on one server of a run
/// with several is told apart from the rest.
pub(crate) fn report_limits_reached(sink: &dyn DiagnosticSink, findings: &[LimitReached]) -> u64 {
    findings.iter().fold(0, |reported, limit| {
        sink.report(
            &DiagnosticBuilder::new(Severity::Warning, DiagnosticCode::Collect(CollectCode::LimitReached), headline(limit))
                // The diagnostic owns its source, while the finding keeps the one it names.
                .with_context(ContextField::Source(Input::Remote(limit.source().clone())))
                .build(),
        );
        reported + 1
    })
}

#[cfg(test)]
mod tests {
    use crate::{stages::limits_reached_report::report_limits_reached, test_reporter::RecordingReporter};
    use cassiopeia_collector::limit_reached::LimitReached;
    use cassiopeia_common::{input::Input, masked_url::MaskedUrl};
    use cassiopeia_diagnostic::{
        code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode},
        context_field::ContextField,
    };
    use cassiopeia_ngsi_v2::settings::entity_limit::EntityLimit;
    use cassiopeia_paged_read::page_limit::PageLimit;
    use cassiopeia_sensorthings::settings::collect_limits::ObservationLimit;
    use pretty_assertions::assert_eq;
    use url::Url;

    #[test]
    fn a_collection_without_limits_reached_says_nothing_and_counts_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_limits_reached(&sink, &[]), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn a_page_limit_is_one_warning_naming_the_limit_and_the_link_not_followed() {
        let sink = RecordingReporter::new();
        let root = Url::parse("https://h.example/v1.1").unwrap();
        let limit = LimitReached::at_next_link(
            MaskedUrl::plain(root.clone()),
            PageLimit::try_from(2).unwrap(),
            Url::parse("https://h.example/v1.1/Datastreams?$skip=2000").unwrap(),
        );

        let total = report_limits_reached(&sink, &[limit]);

        let reported = sink.diagnostics();
        assert_eq!(total, 1);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].code, DiagnosticCode::Collect(CollectCode::LimitReached));
        assert_eq!(reported[0].code.to_string(), "collect-limit-reached");
        assert_eq!(
            reported[0].headline,
            "In `https://h.example/v1.1`, `limits.pages: 2` stopped the read before it collected all it was asked for, so this cycle carries on with what it collected; the next link `https://h.example/v1.1/Datastreams?$skip=2000` was not followed"
        );
        assert_eq!(reported[0].defining, [ContextField::Source(Input::Remote(MaskedUrl::plain(root)))]);
    }

    #[test]
    fn an_observation_limit_names_the_page_holding_the_first_observation_not_written() {
        let sink = RecordingReporter::new();
        let limit = LimitReached::in_page(
            MaskedUrl::plain(Url::parse("https://h.example/v1.1").unwrap()),
            ObservationLimit::try_from(5).unwrap(),
            Url::parse("https://h.example/v1.1/Datastreams(2)/Observations").unwrap(),
        );

        assert_eq!(report_limits_reached(&sink, &[limit]), 1);

        assert_eq!(
            sink.diagnostics()[0].headline,
            "In `https://h.example/v1.1`, `limits.observations: 5` stopped the read before it collected all it was asked for, so this cycle carries on with what it collected; `https://h.example/v1.1/Datastreams(2)/Observations` holds the first Observation the read did not write"
        );
    }

    #[test]
    fn a_page_limit_of_a_broker_names_the_request_not_made() {
        let sink = RecordingReporter::new();
        let limit = LimitReached::before_request(
            MaskedUrl::plain(Url::parse("https://h.example/v2").unwrap()),
            PageLimit::try_from(2).unwrap(),
            Url::parse("https://h.example/v2/entities?limit=2&options=skipForwarding").unwrap(),
        );

        assert_eq!(report_limits_reached(&sink, &[limit]), 1);

        assert_eq!(
            sink.diagnostics()[0].headline,
            "In `https://h.example/v2`, `limits.pages: 2` stopped the read before it collected all it was asked for, so this cycle carries on with what it collected; the request `https://h.example/v2/entities?limit=2&options=skipForwarding` was not made"
        );
    }

    #[test]
    fn an_entity_limit_names_the_limit_and_that_no_later_entity_was_written() {
        let sink = RecordingReporter::new();
        let limit = LimitReached::after_entity(MaskedUrl::plain(Url::parse("https://h.example/v2").unwrap()), EntityLimit::try_from(3).unwrap());

        assert_eq!(report_limits_reached(&sink, &[limit]), 1);

        assert_eq!(
            sink.diagnostics()[0].headline,
            "In `https://h.example/v2`, `limits.entities: 3` stopped the read before it collected all it was asked for, so this cycle carries on with what it collected; no entity served after the one that reached it was written"
        );
    }
}
