use cassiopeia_collector::ngsi_v2::service_paths_unreported::{ServicePathsUnreported, ShadowedPaths, UnreportedCause};
use cassiopeia_common::{input::Input, masked_url::MaskedUrl};
use cassiopeia_diagnostic::{
    code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode},
    context_field::ContextField,
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};
use cassiopeia_reporter::reporter::DiagnosticSink;

/// Why entities come without any `servicePath`.
const NOT_SERVED: &str = "a broker older than Orion 3.11.0 serves no `servicePath`";

/// The one-line summary: the broker, how many entities it served without their service path, what
/// the read identified them by instead, and why they came without it.
fn headline(unreported: &ServicePathsUnreported) -> String {
    let root = unreported.root();
    let served = match unreported.count().get() {
        1 => {
            "1 entity without the service path it is stored under, though the read spans several paths, so it is identified by its id and type alone".to_owned()
        }
        count => format!(
            "{count} entities without the service path they are stored under, though the read spans several paths, so each is identified by its id and type alone"
        ),
    };
    let why = match unreported.cause() {
        UnreportedCause::NotServed(_) => NOT_SERVED.to_owned(),
        UnreportedCause::Shadowed(shadowed) => shadowed_words(shadowed),
        UnreportedCause::Both { not_served, shadowed } => format!("{not_served} carry none, as {NOT_SERVED}, and {}", shadowed_words(shadowed)),
    };
    format!("`{root}` served {served}; {why}")
}

/// Why the entities of `shadowed` came without their path: a user's attribute stood where the
/// builtin would, named in the first of them.
fn shadowed_words(shadowed: &ShadowedPaths) -> String {
    let first = shadowed.first();
    match shadowed.count().get() {
        1 => format!("a user's attribute named `servicePath` stands where the builtin would in {first}"),
        count => format!("a user's attribute named `servicePath` stands where the builtin would in {count} of them, the first {first}"),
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
    use cassiopeia_collector::ngsi_v2::service_paths_unreported::{ServicePathsUnreported, ShadowedPaths, UnreportedCause};
    use cassiopeia_common::{input::Input, masked_url::MaskedUrl};
    use cassiopeia_diagnostic::{
        code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode},
        context_field::ContextField,
    };
    use cassiopeia_ngsi_v2::{api_root::ApiRoot, entity::entity_key::EntityKey};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::num::NonZeroU64;
    use url::Url;

    fn root() -> ApiRoot {
        ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap()
    }

    fn unreported(count: u64) -> ServicePathsUnreported {
        ServicePathsUnreported::new(root(), UnreportedCause::NotServed(NonZeroU64::new(count).unwrap()))
    }

    /// `count` entities in which a user's attribute stood in the builtin's place, the first `u-4`.
    fn shadowed(count: u64) -> ShadowedPaths {
        let Value::Object(served) = json!({"id": "u-4", "type": "Unit"}) else {
            panic!("an object");
        };
        let mut paths = ShadowedPaths::first_of(EntityKey::of(&served).unwrap());
        for _ in 1..count {
            paths.one_more();
        }
        paths
    }

    fn headline_of(cause: UnreportedCause) -> String {
        let sink = RecordingReporter::new();
        report_service_paths_unreported(&sink, Some(&ServicePathsUnreported::new(root(), cause)));
        sink.diagnostics().remove(0).headline
    }

    #[test]
    fn a_users_attribute_in_the_builtins_place_is_named_as_the_cause_with_the_first_entity() {
        assert_eq!(
            headline_of(UnreportedCause::Shadowed(shadowed(1))),
            "`https://h.example/v2` served 1 entity without the service path it is stored under, though the read spans several paths, so it is identified by its id and type alone; a user's attribute named `servicePath` stands where the builtin would in `u-4` of type `Unit`"
        );
        assert!(
            headline_of(UnreportedCause::Shadowed(shadowed(3)))
                .ends_with("a user's attribute named `servicePath` stands where the builtin would in 3 of them, the first `u-4` of type `Unit`")
        );
    }

    #[test]
    fn both_causes_are_named_each_with_its_count() {
        let cause = UnreportedCause::Both {
            not_served: NonZeroU64::new(4).unwrap(),
            shadowed: shadowed(1),
        };

        assert_eq!(
            headline_of(cause),
            "`https://h.example/v2` served 5 entities without the service path they are stored under, though the read spans several paths, so each is identified by its id and type alone; 4 carry none, as a broker older than Orion 3.11.0 serves no `servicePath`, and a user's attribute named `servicePath` stands where the builtin would in `u-4` of type `Unit`"
        );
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
