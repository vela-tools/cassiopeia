use cassiopeia_collector::ngsi_v2::entities_undated::EntitiesUndated;
use cassiopeia_common::{input::Input, masked_url::MaskedUrl};
use cassiopeia_diagnostic::{
    code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode},
    context_field::ContextField,
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};
use cassiopeia_reporter::reporter::DiagnosticSink;

/// The one-line summary: the broker, how many entities it served without a time a read can seek
/// from under its key, `dateCreated` or `dateModified`, and the first of them that has a key.
fn headline(undated: &EntitiesUndated) -> String {
    let root = undated.root();
    let key = undated.key().builtin();
    let count = undated.count().get();
    let what = match count {
        1 => format!(
            "`{root}` served 1 entity without the builtin `{key}`, or with a user's attribute of that name in its place, so the read wrote it without seeking from it"
        ),
        count => format!(
            "`{root}` served {count} entities without the builtin `{key}`, or with a user's attribute of that name in its place, so the read wrote them without seeking from them"
        ),
    };
    match (undated.first(), count) {
        (Some(first), 1) => format!("{what}: {first}"),
        (Some(first), count) => format!("{what}: {first}, and {} more", count.saturating_sub(1)),
        (None, _) => what,
    }
}

/// Names the broker that served a read entities without a time it can seek from, when one did, in
/// one warning, and returns how many warnings that was.
///
/// The warning names its broker as the source, so the brokers of a run with several are told apart.
pub(crate) fn report_entities_undated(sink: &dyn DiagnosticSink, finding: Option<&EntitiesUndated>) -> u64 {
    finding.map_or(0, |undated| {
        sink.report(
            &DiagnosticBuilder::new(Severity::Warning, DiagnosticCode::Collect(CollectCode::EntitiesUndated), headline(undated))
                // The diagnostic owns its source, while the finding keeps the root it names.
                .with_context(ContextField::Source(Input::Remote(MaskedUrl::plain(undated.root().url().clone()))))
                .build(),
        );
        1
    })
}

#[cfg(test)]
mod tests {
    use crate::{stages::entities_undated_report::report_entities_undated, test_reporter::RecordingReporter};
    use cassiopeia_collector::ngsi_v2::entities_undated::EntitiesUndated;
    use cassiopeia_common::{input::Input, masked_url::MaskedUrl};
    use cassiopeia_diagnostic::{
        code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode},
        context_field::ContextField,
    };
    use cassiopeia_ngsi_v2::{api_root::ApiRoot, entity::entity_key::EntityKey, request::seek_key::SeekKey};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::num::NonZeroU64;
    use url::Url;

    /// The finding of a read of `https://h.example/v2` by `key` that wrote `count` entities without a
    /// known time under it, the first of them `E2`.
    fn undated_by(key: SeekKey, count: u64) -> EntitiesUndated {
        let Value::Object(served) = json!({"id": "E2", "type": "AirQualityObserved", "servicePath": {"type": "Text", "value": "/Madrid", "metadata": {}}})
        else {
            panic!("expected an object");
        };
        EntitiesUndated::new(
            ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap(),
            key,
            EntityKey::of(&served),
            NonZeroU64::new(count).unwrap(),
        )
    }

    /// The finding of a current read of `https://h.example/v2` that wrote `count` entities without a
    /// known creation time, the first of them `E2`.
    fn undated(count: u64) -> EntitiesUndated {
        undated_by(SeekKey::DateCreated, count)
    }

    #[test]
    fn a_read_whose_entities_all_carry_their_creation_time_says_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_entities_undated(&sink, None), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn undated_entities_are_one_warning_naming_the_broker_the_count_and_the_first() {
        let sink = RecordingReporter::new();

        let total = report_entities_undated(&sink, Some(&undated(3)));

        let reported = sink.diagnostics();
        assert_eq!(total, 1);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].code, DiagnosticCode::Collect(CollectCode::EntitiesUndated));
        assert_eq!(reported[0].code.to_string(), "collect-entities-undated");
        assert_eq!(
            reported[0].headline,
            "`https://h.example/v2` served 3 entities without the builtin `dateCreated`, or with a user's attribute of that name in its place, so the read wrote them without seeking from them: `E2` of type `AirQualityObserved` in `/Madrid`, and 2 more"
        );
        assert_eq!(
            reported[0].defining,
            [ContextField::Source(Input::Remote(MaskedUrl::plain(
                Url::parse("https://h.example/v2").unwrap()
            )))]
        );
    }

    #[test]
    fn one_undated_entity_is_named_alone() {
        let sink = RecordingReporter::new();

        report_entities_undated(&sink, Some(&undated(1)));

        assert_eq!(
            sink.diagnostics()[0].headline,
            "`https://h.example/v2` served 1 entity without the builtin `dateCreated`, or with a user's attribute of that name in its place, so the read wrote it without seeking from it: `E2` of type `AirQualityObserved` in `/Madrid`"
        );
    }

    #[test]
    fn an_incremental_read_names_the_modification_time_it_seeks_by() {
        let sink = RecordingReporter::new();

        report_entities_undated(&sink, Some(&undated_by(SeekKey::DateModified, 1)));

        assert_eq!(
            sink.diagnostics()[0].headline,
            "`https://h.example/v2` served 1 entity without the builtin `dateModified`, or with a user's attribute of that name in its place, so the read wrote it without seeking from it: `E2` of type `AirQualityObserved` in `/Madrid`"
        );
    }
}
