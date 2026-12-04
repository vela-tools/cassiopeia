use cassiopeia_collector::ngsi_v2::service_paths_unreported::ServicePathsUnreported;
use cassiopeia_common::{input::Input, masked_url::MaskedUrl};
use cassiopeia_diagnostic::{
    code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode},
    context_field::ContextField,
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};
use cassiopeia_reporter::reporter::DiagnosticSink;

/// The one-line summary: the broker, how many entities it served without their service path, and
/// what the read identified them by instead.
fn headline(unreported: &ServicePathsUnreported) -> String {
    let root = unreported.root();
    match unreported.count().get() {
        1 => format!(
            "`{root}` served 1 entity without the service path it is stored under, though the read spans several paths, so it is identified by its id and type alone; a broker older than Orion 3.11.0 serves no `servicePath`"
        ),
        count => format!(
            "`{root}` served {count} entities without the service path they are stored under, though the read spans several paths, so each is identified by its id and type alone; a broker older than Orion 3.11.0 serves no `servicePath`"
        ),
    }
}

/// Names the broker that served a read of several service paths entities without their path, when
/// one did, in one warning, and returns how many warnings that was.
///
/// The warning names its broker as the source, so the brokers of a run with several are told apart.
pub(crate) fn report_service_paths_unreported(sink: &dyn DiagnosticSink, finding: Option<&ServicePathsUnreported>) -> u64 {
    finding.map_or(0, |unreported| {
        sink.report(
            &DiagnosticBuilder::new(
                Severity::Warning,
                DiagnosticCode::Collect(CollectCode::ServicePathsUnreported),
                headline(unreported),
            )
            // The diagnostic owns its source, while the finding keeps the root it names.
            .with_context(ContextField::Source(Input::Remote(MaskedUrl::plain(unreported.root().url().clone()))))
            .build(),
        );
        1
    })
}

#[cfg(test)]
mod tests {
    use crate::{stages::service_paths_unreported_report::report_service_paths_unreported, test_reporter::RecordingReporter};
    use cassiopeia_collector::ngsi_v2::service_paths_unreported::ServicePathsUnreported;
    use cassiopeia_common::{input::Input, masked_url::MaskedUrl};
    use cassiopeia_diagnostic::{
        code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode},
        context_field::ContextField,
    };
    use cassiopeia_ngsi_v2::api_root::ApiRoot;
    use pretty_assertions::assert_eq;
    use std::num::NonZeroU64;
    use url::Url;

    fn unreported(count: u64) -> ServicePathsUnreported {
        ServicePathsUnreported::new(
            ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap(),
            NonZeroU64::new(count).unwrap(),
        )
    }

    #[test]
    fn a_read_whose_entities_all_carry_their_path_says_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_service_paths_unreported(&sink, None), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn unreported_service_paths_are_one_warning_naming_the_broker_and_the_count() {
        let sink = RecordingReporter::new();

        let total = report_service_paths_unreported(&sink, Some(&unreported(2)));

        let reported = sink.diagnostics();
        assert_eq!(total, 1);
        assert_eq!(reported[0].code, DiagnosticCode::Collect(CollectCode::ServicePathsUnreported));
        assert_eq!(reported[0].code.to_string(), "collect-service-paths-unreported");
        assert_eq!(
            reported[0].headline,
            "`https://h.example/v2` served 2 entities without the service path they are stored under, though the read spans several paths, so each is identified by its id and type alone; a broker older than Orion 3.11.0 serves no `servicePath`"
        );
        assert_eq!(
            reported[0].defining,
            [ContextField::Source(Input::Remote(MaskedUrl::plain(
                Url::parse("https://h.example/v2").unwrap()
            )))]
        );
    }

    #[test]
    fn one_entity_without_its_path_is_counted_alone() {
        let sink = RecordingReporter::new();

        report_service_paths_unreported(&sink, Some(&unreported(1)));

        assert!(
            sink.diagnostics()[0]
                .headline
                .contains("served 1 entity without the service path it is stored under")
        );
    }
}
