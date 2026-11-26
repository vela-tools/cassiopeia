use cassiopeia_diagnostic::{
    code::{diagnostic_code::DiagnosticCode, mapping_code::MappingCode},
    context_field::ContextField,
    diagnostic::Diagnostic,
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};
use cassiopeia_mapping::mapping_version::MappingVersion;
use cassiopeia_reporter::reporter::DiagnosticSink;
use semver::Version;
use std::path::Path;

/// The release that removes mapping format v4: the first minor release after the two that follow
/// the one that brought format v5, as the mapping format support policy keeps a deprecated format.
const V4_REMOVAL: Version = Version::new(1, 7, 0);

/// The warning that the mapping document at `document` is written in mapping format v4.
///
/// The document is its one defining context, so two documents in format v4 stay two warnings. The
/// command the cause names takes the path the run loaded, so it runs as written.
fn deprecation_diagnostic(document: &Path) -> Diagnostic {
    let path = document.display();
    DiagnosticBuilder::new(
        Severity::Warning,
        DiagnosticCode::Mapping(MappingCode::FormatDeprecated),
        format!("Mapping `{path}` uses mapping format v4, which Cassiopeia {V4_REMOVAL} removes"),
    )
    .with_cause(format!(
        "Convert it with `cassiopeia mapping migrate {path}`. If something it relies on can't be written in v5, open an issue in the Cassiopeia repository before {V4_REMOVAL}"
    ))
    // The diagnostic outlives the borrowed path it names.
    .with_context(ContextField::MappingDocument(document.to_path_buf()))
    .build()
}

/// Warns about every mapping document of `mappings`, each with the path it was loaded from and the
/// format it is written in, that is written in a deprecated mapping format, once each, and returns
/// how many warnings that was.
///
/// A run reports these once, before any record is read, so a mapping that several inputs share is
/// named once.
pub(crate) fn report_deprecated_formats<'a>(sink: &dyn DiagnosticSink, mappings: impl IntoIterator<Item = (&'a Path, MappingVersion)>) -> u64 {
    mappings
        .into_iter()
        .filter_map(|(document, format)| match format {
            MappingVersion::V4 => Some(deprecation_diagnostic(document)),
            MappingVersion::V5 => None,
        })
        .fold(0, |total: u64, diagnostic| {
            sink.report(&diagnostic);
            total.saturating_add(1)
        })
}

#[cfg(test)]
mod tests {
    use crate::{
        format_deprecation_report::{V4_REMOVAL, report_deprecated_formats},
        test_reporter::RecordingReporter,
    };
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, mapping_code::MappingCode},
        context_field::ContextField,
    };
    use cassiopeia_mapping::mapping_version::MappingVersion;
    use pretty_assertions::{assert_eq, assert_ne};
    use std::path::{Path, PathBuf};

    #[test]
    fn a_v4_document_is_one_warning_naming_the_document_the_removal_release_and_the_migrate_command() {
        let sink = RecordingReporter::new();

        let total = report_deprecated_formats(&sink, [(Path::new("/maps/stations.json5"), MappingVersion::V4)]);

        let reported = sink.diagnostics();
        assert_eq!(total, 1);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].code, DiagnosticCode::Mapping(MappingCode::FormatDeprecated));
        assert_eq!(reported[0].code.to_string(), "mapping-format-deprecated");
        assert_eq!(
            reported[0].headline,
            "Mapping `/maps/stations.json5` uses mapping format v4, which Cassiopeia 1.7.0 removes"
        );
        assert_eq!(
            reported[0].causes,
            [
                "Convert it with `cassiopeia mapping migrate /maps/stations.json5`. If something it relies on can't be written in v5, open an issue in the Cassiopeia repository before 1.7.0"
            ]
        );
        assert_eq!(reported[0].defining, [ContextField::MappingDocument(PathBuf::from("/maps/stations.json5"))]);
        assert_eq!(reported[0].occurrences, 1);
    }

    #[test]
    fn a_v5_document_says_nothing_and_counts_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_deprecated_formats(&sink, [(Path::new("/maps/stations.json5"), MappingVersion::V5)]), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn two_v4_documents_are_two_warnings() {
        let sink = RecordingReporter::new();

        let total = report_deprecated_formats(&sink, [(Path::new("a.json5"), MappingVersion::V4), (Path::new("b.json5"), MappingVersion::V4)]);

        let reported = sink.diagnostics();
        assert_eq!(total, 2);
        assert_eq!(reported.len(), 2);
        assert_ne!(reported[0].defining, reported[1].defining);
    }

    #[test]
    fn the_guides_name_the_release_the_warning_names() {
        let release = format!("Cassiopeia {V4_REMOVAL}");

        assert!(include_str!("../../../docs/mapping-v4.md").contains(&release));
        assert!(include_str!("../../../docs/mapping-format-support.md").contains(&release));
        assert!(include_str!("../../../docs/running.md").contains(&release));
    }
}
