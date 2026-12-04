use cassiopeia_collector::ngsi_v2::cursor_selection_changed::CursorSelectionChanged;
use cassiopeia_common::{input::Input, masked_url::MaskedUrl};
use cassiopeia_diagnostic::{
    code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode},
    context_field::ContextField,
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};
use cassiopeia_reporter::reporter::DiagnosticSink;

/// The one-line summary: the cursor, the broker, and what the read did instead of resuming.
fn headline(changed: &CursorSelectionChanged) -> String {
    format!(
        "Cursor '{}' recorded another selection of `{}` than the input now asks for, so the read ignored its position, started again at its `initial` point, or from nothing without one, and replaces the position once the cycle completes; every selected entity modified since that start is sent once more",
        changed.cursor(),
        changed.root()
    )
}

/// Names the cursor whose recorded selection differs from its input's, when one does, in one
/// warning, and returns how many warnings that was.
///
/// The warning names its broker as the source, so the brokers of a run with several are told apart.
pub(crate) fn report_cursor_selection_changed(sink: &dyn DiagnosticSink, finding: Option<&CursorSelectionChanged>) -> u64 {
    finding.map_or(0, |changed| {
        sink.report(
            &DiagnosticBuilder::new(
                Severity::Warning,
                DiagnosticCode::Collect(CollectCode::CursorSelectionChanged),
                headline(changed),
            )
            // The diagnostic owns its source, while the finding keeps the root it names.
            .with_context(ContextField::Source(Input::Remote(MaskedUrl::plain(changed.root().url().clone()))))
            .build(),
        );
        1
    })
}

#[cfg(test)]
mod tests {
    use crate::{stages::cursor_selection_changed_report::report_cursor_selection_changed, test_reporter::RecordingReporter};
    use cassiopeia_collector::ngsi_v2::cursor_selection_changed::CursorSelectionChanged;
    use cassiopeia_common::{input::Input, masked_url::MaskedUrl};
    use cassiopeia_diagnostic::{
        code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode},
        context_field::ContextField,
    };
    use cassiopeia_ngsi_v2::api_root::ApiRoot;
    use pretty_assertions::assert_eq;
    use url::Url;

    #[test]
    fn a_read_of_an_unchanged_selection_says_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_cursor_selection_changed(&sink, None), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn a_changed_selection_is_one_warning_naming_the_cursor_and_the_broker() {
        let sink = RecordingReporter::new();
        let changed = CursorSelectionChanged::new(
            ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap(),
            "madrid-air".parse().unwrap(),
        );

        let total = report_cursor_selection_changed(&sink, Some(&changed));

        let reported = sink.diagnostics();
        assert_eq!(total, 1);
        assert_eq!(reported[0].code, DiagnosticCode::Collect(CollectCode::CursorSelectionChanged));
        assert_eq!(reported[0].code.to_string(), "collect-cursor-selection-changed");
        assert_eq!(
            reported[0].headline,
            "Cursor 'madrid-air' recorded another selection of `https://h.example/v2` than the input now asks for, so the read ignored its position, started again at its `initial` point, or from nothing without one, and replaces the position once the cycle completes; every selected entity modified since that start is sent once more"
        );
        assert_eq!(
            reported[0].defining,
            [ContextField::Source(Input::Remote(MaskedUrl::plain(
                Url::parse("https://h.example/v2").unwrap()
            )))]
        );
    }
}
