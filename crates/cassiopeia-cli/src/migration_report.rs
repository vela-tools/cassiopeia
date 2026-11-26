use crate::migrate::{FileMigration, FileOutcome};
use cassiopeia_mapping_v4::migration::{
    migrated_mapping::MigratedMapping,
    migration_finding::{FindingKind, FindingPath, MigrationFinding},
};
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
/// migrated, which `--check` reports rather than fails on, with why.
#[must_use]
pub fn render_migration_report(files: &[FileMigration], rendering: Rendering) -> String {
    files.iter().flat_map(|file| file_lines(file, rendering)).collect::<Vec<String>>().join("\n")
}

/// The lines of one file.
fn file_lines(file: &FileMigration, rendering: Rendering) -> Vec<String> {
    let name = paint(PRIMARY, &file.path().display().to_string(), rendering);
    match file.outcome() {
        FileOutcome::AlreadyV5 => vec![format!("{name}: already in mapping format v5, left unchanged")],
        FileOutcome::Unreadable(error) => vec![format!("{name}: {}: {error}", paint(ERROR, "cannot be migrated", rendering))],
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
        migrate::{MigrationSource, MigrationTarget, migrate_mappings},
        migration_report::render_migration_report,
    };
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

        let report = render_migration_report(run.files(), Rendering::Plain);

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
            render_migration_report(run.files(), Rendering::Plain),
            format!("{}: already in mapping format v5, left unchanged", path.display())
        );
    }
}
