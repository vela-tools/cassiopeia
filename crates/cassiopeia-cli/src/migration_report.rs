use crate::migrate::{FileMigration, FileOutcome};
use cassiopeia_diagnostic::{
    code::{diagnostic_code::DiagnosticCode, run_code::RunCode},
    diagnostic_builder::from_error,
    severity::Severity,
    verbosity::Verbosity,
};
use cassiopeia_mapping_v4::migration::{
    migrated_mapping::MigratedMapping,
    migration_finding::{FindingKind, FindingPath, MigrationFinding},
};
use cassiopeia_reporter::backend::terminal::diagnostic_lines::diagnostic_lines;
use cassiopeia_terminal_style::{
    paint::paint,
    palette::{ACCENT, ERROR, HIGHLIGHT, MUTED, PRIMARY},
    rendering::Rendering,
};

/// Renders the report of a `mapping migrate` run for standard error: per file, a line counting what
/// it found, `stations.json5: 12 exact, 2 rewritten, 1 changed, 1 dropped`, and a line for each
/// finding it lists, such as ``rewritten `station.name`: <cause>. Idiomatic: <form>.``
///
/// A file in mapping format v5 already is reported as left unchanged, and one that cannot be
/// migrated, which `--check` reports rather than fails on, with why: its causes beneath it, as much
/// of them as `verbosity` shows of a command that fails.
#[must_use]
pub fn render_migration_report(files: &[FileMigration], verbosity: Verbosity, rendering: Rendering) -> String {
    files
        .iter()
        .flat_map(|file| file_lines(file, verbosity, rendering))
        .collect::<Vec<String>>()
        .join("\n")
}

/// The lines of one file.
fn file_lines(file: &FileMigration, verbosity: Verbosity, rendering: Rendering) -> Vec<String> {
    let name = paint(PRIMARY, &file.path().display().to_string(), rendering);
    match file.outcome() {
        FileOutcome::AlreadyV5 => vec![format!("{name}: already in mapping format v5, left unchanged")],
        FileOutcome::Unreadable(error) => {
            // The code a migration that fails outside `--check` is reported under; the lines show none.
            let diagnostic = from_error(Severity::Error, DiagnosticCode::Run(RunCode::Failed), error).build();
            let mut lines = vec![format!("{name}: {}: {}", paint(ERROR, "cannot be migrated", rendering), diagnostic.headline())];
            // The headline is on the file's line, so only the rows beneath it are taken.
            lines.extend(diagnostic_lines(&diagnostic, verbosity, rendering).into_iter().skip(1));
            lines
        }
        FileOutcome::Migrated(migrated) => {
            let mut lines = vec![format!("{name}: {}", counts(migrated))];
            lines.extend(migrated.findings().iter().map(|finding| finding_line(finding, rendering)));
            lines
        }
    }
}

/// The counts of one migrated file: its exact conversions and its findings by kind, the applied
/// ones only when there are any.
fn counts(migrated: &MigratedMapping) -> String {
    let count = |kind: FindingKind| migrated.count_of(&kind);
    let counts = format!(
        "{} exact, {} rewritten, {} changed, {} dropped",
        migrated.exact(),
        count(FindingKind::Rewritten { idiomatic: None }),
        count(FindingKind::Changed),
        count(FindingKind::Dropped)
    );
    match count(FindingKind::Applied) {
        0 => counts,
        applied => format!("{counts}, {applied} applied"),
    }
}

/// The line of one finding: its kind, where it is, what it causes, and the idiomatic form of a
/// rewritten one. A key of the v4 document is named by its cause, which names where it is itself.
fn finding_line(finding: &MigrationFinding, rendering: Rendering) -> String {
    let style = match finding.kind() {
        FindingKind::Rewritten { .. } | FindingKind::Applied => ACCENT,
        FindingKind::Changed => HIGHLIGHT,
        FindingKind::Dropped => MUTED,
    };
    let kind = paint(style, finding.kind().word(), rendering);
    let cause = finding.cause();
    let line = match finding.path() {
        FindingPath::V4Site(_) => format!("{kind}: {cause}."),
        FindingPath::Declaration(_) | FindingPath::Document => format!("{kind} {}: {cause}.", finding.path()),
    };
    match finding.kind() {
        FindingKind::Rewritten { idiomatic: Some(idiomatic) } => format!("{line} Idiomatic: {idiomatic}."),
        FindingKind::Rewritten { idiomatic: None } | FindingKind::Changed | FindingKind::Dropped | FindingKind::Applied => line,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        migrate::{FileOutcome, MigrationSource, MigrationTarget, migrate_mappings},
        migration_report::render_migration_report,
    };
    use cassiopeia_diagnostic::{cause::causes_of, verbosity::Verbosity};
    use cassiopeia_mapping_v4::migration::migration_style::MigrationStyle;
    use cassiopeia_terminal_style::rendering::Rendering;
    use pretty_assertions::assert_eq;
    use std::fs::write;
    use tempfile::TempDir;

    /// The issue's example of a v4 mapping, opening with a comment.
    const EXAMPLE: &str = r#"// The weather stations.
{
    version: "v4",
    dataModel: "WeatherObserved",
    identity: { entityName: "{{ station_id }}" },
    attributes: {
        name: { source: "{{ name }}" },
        temperature: {
            source: "{{ t }}",
            transformation: "float",
            properties: {
                observedAt: { source: "{{ time }}", transformation: "datetime" },
                unitCode: { source: "CEL" },
            },
        },
        refDevice: { type: "Relationship", source: "{{ device_id }}", target: { entity: "Device" } },
        forecast: {
            transformation: "float",
            instances: [
                { source: "{{ ecmwf }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:ecmwf" } } },
                { source: "{{ gfs }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:gfs" } } },
            ],
        },
    },
}
"#;

    #[test]
    fn the_report_counts_each_kind_and_lists_every_finding() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("stations.json5");
        write(&path, EXAMPLE).unwrap();
        let run = migrate_mappings(&MigrationSource::Mapping(path.clone()), &MigrationTarget::Check, MigrationStyle::Exact).unwrap();

        let report = render_migration_report(run.files(), Verbosity::Concise, Rendering::Plain);

        let name = path.display();
        assert_eq!(
            report,
            format!(
                "{name}: 5 exact, 1 rewritten, 0 changed, 1 dropped\n\
                 dropped the document: its JSON5 comments are not kept.\n\
                 rewritten `weatherObserved.name`: v4 reads a Property declaring no `transformation` as text, which `as: \"string\"` keeps. \
                 Idiomatic: leave out `as`, where a value that is no text, such as a JSON number, is written as it is instead of as its text."
            )
        );
    }

    #[test]
    fn a_v5_file_is_reported_left_unchanged() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("v5.json5");
        write(&path, r#"{ version: "v5", entities: { t: { id: "urn:ngsi-ld:T:1", type: "T" } } }"#).unwrap();
        let run = migrate_mappings(&MigrationSource::Mapping(path.clone()), &MigrationTarget::Check, MigrationStyle::Exact).unwrap();

        assert_eq!(
            render_migration_report(run.files(), Verbosity::Concise, Rendering::Plain),
            format!("{}: already in mapping format v5, left unchanged", path.display())
        );
    }

    #[test]
    fn a_manifest_check_cannot_read_is_reported_as_a_file_that_cannot_be_migrated() {
        let directory = TempDir::new().unwrap();
        let manifest = directory.path().join("missing.json5");
        let run = migrate_mappings(&MigrationSource::Manifest(manifest.clone()), &MigrationTarget::Check, MigrationStyle::Exact).unwrap();

        let report = render_migration_report(run.files(), Verbosity::Concise, Rendering::Plain);

        let headline = format!(
            "{}: cannot be migrated: Failed to read the manifest at '{}'",
            manifest.display(),
            manifest.display()
        );
        assert!(report.starts_with(&headline), "{report}");
    }

    #[test]
    fn a_file_that_cannot_be_migrated_is_reported_with_its_causes_at_the_run_s_verbosity() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("broken.json5");
        write(&path, "{ version: ").unwrap();
        let run = migrate_mappings(&MigrationSource::Mapping(path.clone()), &MigrationTarget::Check, MigrationStyle::Exact).unwrap();
        let FileOutcome::Unreadable(error) = run.files()[0].outcome() else {
            panic!("a truncated document cannot be migrated");
        };
        let causes = causes_of(error);

        let concise = render_migration_report(run.files(), Verbosity::Concise, Rendering::Plain);
        let full = render_migration_report(run.files(), Verbosity::Full, Rendering::Plain);

        // A cause can span lines of its own, such as a parser's excerpt of the document, which the
        // report hangs under the cause's row, so the report is searched for each line of each cause.
        let [outermost, .., root] = causes.as_slice() else {
            panic!("a document that cannot be parsed fails with a cause beneath its outermost one: {error:?}");
        };
        let headline = format!("{}: cannot be migrated: {error}\n", path.display());
        assert!(concise.starts_with(&headline), "{concise}");
        for line in outermost.as_str().lines().chain(root.as_str().lines()) {
            assert!(concise.contains(line), "{line:?} not in {concise}");
        }
        assert!(full.starts_with(&headline), "{full}");
        for line in causes.iter().flat_map(|cause| cause.as_str().lines()) {
            assert!(full.contains(line), "{line:?} not in {full}");
        }
    }
}
