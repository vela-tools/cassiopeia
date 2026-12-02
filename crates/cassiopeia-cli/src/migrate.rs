use crate::{
    convert::plain_json,
    error::{CliError, IoAction, Result},
};
use cassiopeia_manifest::{manifest::Manifest, mapping_binding::MappingBinding};
use cassiopeia_mapping::mapping_file::MappingFile;
use cassiopeia_mapping_v4::migration::{
    migrate::migrate,
    migrated_mapping::{MigratedMapping, Migration},
    migration_style::MigrationStyle,
};
use getset::Getters;
use std::{
    borrow::Cow,
    fs::{metadata, read_to_string, write},
    path::{Path, PathBuf},
    process::ExitCode,
};

/// What `mapping migrate` migrates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationSource {
    /// One mapping file.
    Mapping(PathBuf),
    /// Every mapping a manifest references, each once, in the order the manifest names them.
    Manifest(PathBuf),
}

/// Where `mapping migrate` writes what it migrates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationTarget {
    /// The v5 text to standard output.
    Stdout,
    /// The v5 text to a new file at this path, refusing one that exists.
    Output(PathBuf),
    /// The v5 text over each mapping file migrated.
    Replace,
    /// Nothing: only the verdict, which the exit status gives.
    Check,
}

/// What migrating one mapping file gave.
#[derive(Debug)]
pub enum FileOutcome {
    /// The file is in mapping format v5 already, and is left alone.
    AlreadyV5,
    /// The file migrated.
    Migrated(MigratedMapping),
    /// The file cannot be read or migrated, which `--check` reports rather than fails on: a mapping,
    /// or the manifest naming the mappings.
    Unreadable(CliError),
}

/// One file `mapping migrate` read, and what migrating it gave: a mapping, or under `--check` the
/// manifest naming the mappings when it cannot be read.
#[derive(Debug, Getters)]
#[getset(get = "pub")]
pub struct FileMigration {
    /// The mapping file, or the manifest that cannot be read.
    path: PathBuf,
    /// What migrating it gave.
    outcome: FileOutcome,
}

/// The verdict of `mapping migrate --check` over every mapping it read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationVerdict {
    /// Every mapping migrates with no difference in output, or is in v5 already.
    Exact,
    /// A mapping migrates to a form whose output differs from v4's.
    Changed,
    /// A mapping, or the manifest naming the mappings, cannot be read.
    Unreadable,
}

impl MigrationVerdict {
    /// The exit status the verdict is given as: `0`, `1` and `2`.
    #[must_use]
    pub const fn status(self) -> u8 {
        match self {
            MigrationVerdict::Exact => 0,
            MigrationVerdict::Changed => 1,
            MigrationVerdict::Unreadable => 2,
        }
    }

    /// The process exit code of the verdict.
    pub fn exit_code(self) -> ExitCode {
        ExitCode::from(self.status())
    }
}

/// What one run of `mapping migrate` did: every file it read, and what migrating each gave.
#[derive(Debug, Getters)]
#[getset(get = "pub")]
pub struct MigrationRun {
    /// Every mapping file read, in order.
    files: Vec<FileMigration>,
}

impl MigrationRun {
    /// The verdict over every file: unreadable when one is, else changed when one changes output,
    /// else exact.
    #[must_use]
    pub fn verdict(&self) -> MigrationVerdict {
        if self.files.iter().any(|file| matches!(file.outcome, FileOutcome::Unreadable(_))) {
            MigrationVerdict::Unreadable
        } else if self
            .files
            .iter()
            .any(|file| matches!(&file.outcome, FileOutcome::Migrated(migrated) if migrated.changes_output()))
        {
            MigrationVerdict::Changed
        } else {
            MigrationVerdict::Exact
        }
    }

    /// The v5 text of the first file migrated, which `mapping migrate` with no option prints to
    /// standard output.
    #[must_use]
    pub fn printed_text(&self) -> Option<&str> {
        self.files.iter().find_map(|file| match &file.outcome {
            FileOutcome::Migrated(migrated) => Some(migrated.text().as_str()),
            FileOutcome::AlreadyV5 | FileOutcome::Unreadable(_) => None,
        })
    }
}

/// Migrates the mappings `source` names to mapping format v5, converting as `style` says, and writes
/// them as `target` says.
///
/// Every mapping is migrated in memory before anything is written, so one that cannot be migrated
/// leaves every file as it was. A mapping in v5 already is reported and left alone. Under
/// [`MigrationTarget::Check`] nothing is written, and a manifest or a mapping that cannot be read is
/// reported rather than failed on.
///
/// # Errors
/// Returns [`CliError::ReadManifest`] for a manifest that cannot be read,
/// [`CliError::MappingNotFound`] and [`CliError::MigrateMapping`] for a mapping that cannot be
/// migrated, each outside `--check`, [`CliError::FileAlreadyExists`] for an `--output` that exists,
/// and [`CliError::FileOperation`] for a file that cannot be read or written.
pub fn migrate_mappings(source: &MigrationSource, target: &MigrationTarget, style: MigrationStyle) -> Result<MigrationRun> {
    let paths = match source {
        // The run owns the paths it reports, apart from the source naming them.
        MigrationSource::Mapping(mapping) => vec![mapping.clone()],
        MigrationSource::Manifest(manifest) => match (manifest_mappings(manifest), target) {
            (Ok(paths), _) => paths,
            // A failed command exits 1, the status of a `changed` verdict, so a check that cannot read
            // its manifest reports it as a file that cannot be read, whose verdict exits 2.
            (Err(error), MigrationTarget::Check) => {
                // The run owns the path it reports, apart from the source naming it.
                let file = FileMigration {
                    path: manifest.clone(),
                    outcome: FileOutcome::Unreadable(error),
                };
                return Ok(MigrationRun { files: vec![file] });
            }
            (Err(error), MigrationTarget::Stdout | MigrationTarget::Output(_) | MigrationTarget::Replace) => return Err(error),
        },
    };
    if let MigrationTarget::Output(output) = target
        && metadata(output).is_ok()
    {
        // The error owns the path it names, apart from the target.
        return Err(CliError::FileAlreadyExists { path: output.clone() });
    }
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        let outcome = match (migrate_file(&path, style), target) {
            (Ok(outcome), _) => outcome,
            (Err(error), MigrationTarget::Check) => FileOutcome::Unreadable(error),
            (Err(error), MigrationTarget::Stdout | MigrationTarget::Output(_) | MigrationTarget::Replace) => return Err(error),
        };
        files.push(FileMigration { path, outcome });
    }
    write_migrated(&files, target)?;
    Ok(MigrationRun { files })
}

/// Every mapping file the manifest at `manifest` references, each once however its paths name it,
/// in the order it names them, by the path it first names it by.
fn manifest_mappings(manifest: &Path) -> Result<Vec<PathBuf>> {
    let manifest = Manifest::from_file(manifest).map_err(|source| CliError::ReadManifest {
        path: manifest.to_path_buf(),
        source,
    })?;
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut files: Vec<MappingFile> = Vec::new();
    for input in manifest.inputs().iter() {
        let mappings = match input.mapping_binding() {
            MappingBinding::Single { mapping } => vec![mapping.as_path()],
            MappingBinding::Collections { mappings } => mappings.iter().map(|collection| collection.mapping().as_path()).collect(),
        };
        for mapping in mappings {
            let first = match MappingFile::of(mapping) {
                Ok(file) if files.contains(&file) => false,
                Ok(file) => {
                    files.push(file);
                    true
                }
                // A path naming no file resolves to none, so it is compared as written; migrating it
                // reports the file missing.
                Err(_) => !paths.iter().any(|path| path == mapping),
            };
            if first {
                paths.push(mapping.to_path_buf());
            }
        }
    }
    Ok(paths)
}

/// What migrating the mapping file at `path` as `style` says gives.
fn migrate_file(path: &Path, style: MigrationStyle) -> Result<FileOutcome> {
    if metadata(path).is_err() {
        return Err(CliError::MappingNotFound { path: path.to_path_buf() });
    }
    let content = read_to_string(path).map_err(|source| CliError::FileOperation {
        source,
        path: path.to_path_buf(),
        action: IoAction::Read,
    })?;
    match migrate(&content, path, style) {
        Ok(Migration::AlreadyV5) => Ok(FileOutcome::AlreadyV5),
        Ok(Migration::Migrated(migrated)) => Ok(FileOutcome::Migrated(migrated)),
        Err(source) => Err(CliError::MigrateMapping {
            path: path.to_path_buf(),
            source: Box::new(source),
        }),
    }
}

/// Writes the migrated text of `files` as `target` says: to the new `--output` file, or over each
/// file migrated. The text for standard output is the run's to print.
fn write_migrated(files: &[FileMigration], target: &MigrationTarget) -> Result<()> {
    let mut migrated = files.iter().filter_map(|file| match &file.outcome {
        FileOutcome::Migrated(migrated) => Some((&file.path, migrated)),
        FileOutcome::AlreadyV5 | FileOutcome::Unreadable(_) => None,
    });
    match target {
        MigrationTarget::Stdout | MigrationTarget::Check => Ok(()),
        MigrationTarget::Output(output) => migrated.next().map_or(Ok(()), |(_, migrated)| write_mapping(output, migrated)),
        MigrationTarget::Replace => migrated.try_for_each(|(path, migrated)| write_mapping(path, migrated)),
    }
}

/// Writes the migrated mapping `migrated` to the file at `path`: as plain JSON when it is a `.json`
/// file, which a JSON reader of the file has to keep reading, and as the JSON5 the migration printed
/// otherwise.
fn write_mapping(path: &Path, migrated: &MigratedMapping) -> Result<()> {
    let text = if is_json_file(path) {
        Cow::Owned(plain_json(migrated.text(), path, path)?)
    } else {
        Cow::Borrowed(migrated.text().as_str())
    };
    write(path, text.as_bytes()).map_err(|source| CliError::FileOperation {
        source,
        path: path.to_path_buf(),
        action: IoAction::Write,
    })
}

/// Whether the file at `path` is a `.json` file, whatever the case of its extension.
fn is_json_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
}

#[cfg(test)]
mod tests {
    use crate::{
        error::CliError,
        migrate::{FileOutcome, MigrationSource, MigrationTarget, MigrationVerdict, migrate_mappings},
    };
    use cassiopeia_mapping_v4::migration::migration_style::MigrationStyle;
    use pretty_assertions::assert_eq;
    use serde_json::Value;
    use std::{
        fs::{create_dir, read_to_string, write},
        path::{Path, PathBuf},
    };
    use tempfile::TempDir;

    /// A v4 mapping that migrates exactly.
    const EXACT: &str =
        r#"{ version: "v4", dataModel: "T", identity: { entityName: "{{ id }}" }, attributes: { t: { source: "{{ t }}", transformation: "float" } } }"#;

    /// A v4 mapping whose migration changes its output: a member typed as a `ListProperty`.
    const CHANGED: &str = r#"{ version: "v4", dataModel: "T", identity: { entityName: "{{ id }}" }, attributes: { obj: { transformation: "object", mappings: { b: { type: "ListProperty", source: "{{ y }}" } } } } }"#;

    /// A v5 mapping.
    const V5: &str = r#"{ version: "v5", entities: { t: { id: "urn:ngsi-ld:T:1", type: "T" } } }"#;

    /// A mapping that is no JSON5.
    const UNREADABLE: &str = "{ version: ";

    /// `content` written to `name` in `directory`.
    fn file(directory: &TempDir, name: &str, content: &str) -> PathBuf {
        let path = directory.path().join(name);
        write(&path, content).unwrap();
        path
    }

    fn mapping(path: &Path) -> MigrationSource {
        MigrationSource::Mapping(path.to_path_buf())
    }

    #[test]
    fn with_no_option_the_v5_text_is_given_for_standard_output_and_the_file_is_left_alone() {
        let directory = TempDir::new().unwrap();
        let path = file(&directory, "m.json5", EXACT);

        let run = migrate_mappings(&mapping(&path), &MigrationTarget::Stdout, MigrationStyle::Exact).unwrap();

        assert!(
            run.printed_text().is_some_and(|text| text.contains(r#"version: "v5""#)),
            "{:?}",
            run.printed_text()
        );
        assert_eq!(read_to_string(&path).unwrap(), EXACT);
    }

    #[test]
    fn an_output_is_written_as_a_new_file_and_an_existing_one_is_refused() {
        let directory = TempDir::new().unwrap();
        let path = file(&directory, "m.json5", EXACT);
        let output = directory.path().join("v5.json5");
        let target = MigrationTarget::Output(directory.path().join("v5.json5"));

        migrate_mappings(&mapping(&path), &target, MigrationStyle::Exact).unwrap();
        assert!(read_to_string(&output).unwrap().contains(r#"version: "v5""#));

        let refused = migrate_mappings(&mapping(&path), &target, MigrationStyle::Exact).unwrap_err();
        assert!(matches!(refused, CliError::FileAlreadyExists { path } if path == output));
    }

    #[test]
    fn replace_overwrites_the_mapping_with_its_v5_form() {
        let directory = TempDir::new().unwrap();
        let path = file(&directory, "m.json5", EXACT);

        migrate_mappings(&mapping(&path), &MigrationTarget::Replace, MigrationStyle::Exact).unwrap();

        assert!(read_to_string(&path).unwrap().contains(r#"version: "v5""#));
    }

    #[test]
    fn a_json_file_replaced_or_written_as_the_output_holds_the_migration_as_plain_json() {
        let directory = TempDir::new().unwrap();
        let replaced = file(&directory, "m.json", EXACT);
        let output = directory.path().join("v5.JSON");

        let run = migrate_mappings(&mapping(&replaced), &MigrationTarget::Replace, MigrationStyle::Exact).unwrap();
        migrate_mappings(
            &mapping(&file(&directory, "n.json5", EXACT)),
            &MigrationTarget::Output(directory.path().join("v5.JSON")),
            MigrationStyle::Exact,
        )
        .unwrap();

        let printed: Value = serde_json5::from_str(run.printed_text().unwrap()).unwrap();
        for written in [replaced, output] {
            let content = read_to_string(&written).unwrap();
            let document: Value = serde_json::from_str(&content).unwrap_or_else(|error| panic!("{}: {error}\n{content}", written.display()));
            assert_eq!(document, printed, "{}", written.display());
        }
    }

    #[test]
    fn check_gives_each_verdict_and_writes_nothing() {
        let directory = TempDir::new().unwrap();
        for (content, verdict) in [
            (EXACT, MigrationVerdict::Exact),
            (CHANGED, MigrationVerdict::Changed),
            (UNREADABLE, MigrationVerdict::Unreadable),
        ] {
            let path = file(&directory, "m.json5", content);

            let run = migrate_mappings(&mapping(&path), &MigrationTarget::Check, MigrationStyle::Exact).unwrap();

            assert_eq!(run.verdict(), verdict, "{content}");
            assert_eq!(read_to_string(&path).unwrap(), content);
            assert_eq!(directory.path().read_dir().unwrap().count(), 1);
        }
    }

    #[test]
    fn check_with_idiomatic_is_changed_once_an_alternative_is_applied() {
        let directory = TempDir::new().unwrap();
        let path = file(&directory, "m.json5", EXACT);

        let run = migrate_mappings(&mapping(&path), &MigrationTarget::Check, MigrationStyle::Idiomatic).unwrap();

        assert_eq!(run.verdict(), MigrationVerdict::Changed);
        assert_eq!(read_to_string(&path).unwrap(), EXACT);
    }

    #[test]
    fn a_manifest_replace_migrates_its_v4_mappings_and_leaves_a_v5_one_as_it_was() {
        let directory = TempDir::new().unwrap();
        let v4 = file(&directory, "a.json5", EXACT);
        let v5 = file(&directory, "b.json5", V5);
        let manifest = file(
            &directory,
            "manifest.json5",
            r#"{ version: "v1", inputs: [{ source: "a.csv", mapping: "a.json5" }, { source: "b.csv", mapping: "b.json5" }, { source: "c.csv", mapping: "a.json5" }] }"#,
        );

        let run = migrate_mappings(&MigrationSource::Manifest(manifest), &MigrationTarget::Replace, MigrationStyle::Exact).unwrap();

        assert!(read_to_string(&v4).unwrap().contains(r#"version: "v5""#));
        assert_eq!(read_to_string(&v5).unwrap(), V5);
        assert_eq!(run.files().len(), 2);
        assert!(matches!(run.files()[1].outcome(), FileOutcome::AlreadyV5));
    }

    #[test]
    fn a_manifest_naming_one_mapping_by_two_paths_migrates_it_once_by_the_path_it_first_names() {
        let directory = TempDir::new().unwrap();
        let path = file(&directory, "a.json5", EXACT);
        create_dir(directory.path().join("elsewhere")).unwrap();
        let manifest = file(
            &directory,
            "manifest.json5",
            r#"{ version: "v1", inputs: [{ source: "a.csv", mapping: "a.json5" }, { source: "b.csv", mapping: "elsewhere/../a.json5" }] }"#,
        );

        let run = migrate_mappings(&MigrationSource::Manifest(manifest), &MigrationTarget::Check, MigrationStyle::Exact).unwrap();

        assert_eq!(run.files().len(), 1, "{:?}", run.files());
        let reported = run.files()[0].path();
        assert_eq!(reported.canonicalize().unwrap(), path.canonicalize().unwrap());
        assert!(!reported.iter().any(|part| part == "elsewhere"), "{reported:?}");
    }

    #[test]
    fn a_manifest_naming_one_missing_mapping_twice_reports_it_once() {
        let directory = TempDir::new().unwrap();
        let manifest = file(
            &directory,
            "manifest.json5",
            r#"{ version: "v1", inputs: [{ source: "a.csv", mapping: "gone.json5" }, { source: "b.csv", mapping: "gone.json5" }] }"#,
        );

        let run = migrate_mappings(&MigrationSource::Manifest(manifest), &MigrationTarget::Check, MigrationStyle::Exact).unwrap();

        assert_eq!(run.files().len(), 1, "{:?}", run.files());
        assert!(matches!(run.files()[0].outcome(), FileOutcome::Unreadable(CliError::MappingNotFound { .. })));
    }

    #[test]
    fn a_manifest_replace_with_an_unreadable_mapping_writes_nothing_and_fails() {
        let directory = TempDir::new().unwrap();
        let v4 = file(&directory, "a.json5", EXACT);
        file(&directory, "b.json5", UNREADABLE);
        let manifest = file(
            &directory,
            "manifest.json5",
            r#"{ version: "v1", inputs: [{ source: "a.csv", mapping: "a.json5" }, { source: "b.csv", mapping: "b.json5" }] }"#,
        );

        let error = migrate_mappings(&MigrationSource::Manifest(manifest), &MigrationTarget::Replace, MigrationStyle::Exact).unwrap_err();

        assert!(matches!(error, CliError::MigrateMapping { .. }), "{error}");
        assert_eq!(read_to_string(&v4).unwrap(), EXACT);
    }

    #[test]
    fn check_reports_a_manifest_it_cannot_read_as_a_file_that_cannot_be_read_whose_status_is_2() {
        let directory = TempDir::new().unwrap();
        let manifest = directory.path().join("missing.json5");

        let run = migrate_mappings(&MigrationSource::Manifest(manifest.clone()), &MigrationTarget::Check, MigrationStyle::Exact).unwrap();

        assert_eq!(run.files().len(), 1);
        assert_eq!(run.files()[0].path(), &manifest);
        assert!(
            matches!(run.files()[0].outcome(), FileOutcome::Unreadable(CliError::ReadManifest { .. })),
            "{:?}",
            run.files()[0].outcome()
        );
        assert_eq!(run.verdict(), MigrationVerdict::Unreadable);
        assert_eq!(run.verdict().status(), 2);
        assert_eq!(directory.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn a_manifest_replace_fails_on_a_manifest_it_cannot_read() {
        let directory = TempDir::new().unwrap();
        let manifest = directory.path().join("missing.json5");

        let error = migrate_mappings(&MigrationSource::Manifest(manifest), &MigrationTarget::Replace, MigrationStyle::Exact).unwrap_err();

        assert!(matches!(error, CliError::ReadManifest { .. }), "{error}");
    }

    #[test]
    fn a_v5_mapping_alone_is_reported_left_alone_and_exact() {
        let directory = TempDir::new().unwrap();
        let path = file(&directory, "m.json5", V5);

        let run = migrate_mappings(&mapping(&path), &MigrationTarget::Replace, MigrationStyle::Exact).unwrap();

        assert!(matches!(run.files()[0].outcome(), FileOutcome::AlreadyV5));
        assert_eq!(read_to_string(&path).unwrap(), V5);
        assert_eq!(run.verdict(), MigrationVerdict::Exact);
    }

    #[test]
    fn each_verdict_is_its_exit_status() {
        assert_eq!(
            [MigrationVerdict::Exact, MigrationVerdict::Changed, MigrationVerdict::Unreadable].map(MigrationVerdict::status),
            [0, 1, 2]
        );
    }
}
