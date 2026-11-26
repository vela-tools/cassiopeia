//! The golden corpus run with every v4 mapping migrated to mapping format v5: each case whose
//! migration lists no `changed` finding writes the entities its snapshots record, but for the
//! inputs the migration guide lists as read differently by v5, where the case differs only there.

use crate::end_to_end::golden::{
    CORPUS,
    case::GoldenCase,
    mismatch::entities_mismatch,
    run::run_view,
    stored_snapshot::stored_value,
    view::{REPRESENTATIONS, View},
};
use cassiopeia_mapping_v4::migration::{migrate::migrate, migrated_mapping::Migration, migration_error::MigrationError, migration_style::MigrationStyle};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use temp_dir::TempDir;

/// A case whose records exercise an input the migration guide lists as read differently by v5: the
/// member of one entity that differs, and why.
struct EdgeInput {
    /// The case, by its directory relative to the corpus.
    case: &'static str,
    /// The `id` of the entity that differs.
    entity: &'static str,
    /// The member of that entity that differs.
    member: &'static str,
    /// The input, as the migration guide lists it.
    reason: &'static str,
}

/// The cases whose records exercise an input v5 reads differently, each differing only at its
/// member.
const EDGE_INPUTS: [EdgeInput; 1] = [EdgeInput {
    case: "structure/language-map-string",
    entity: "urn:ngsi-ld:Place:P3",
    member: "description",
    reason: "a whitespace-only `languageMap` entry, which v5 leaves out",
}];

/// `entities` without the member `member` of the entity whose `id` is `entity`.
fn without_member(entities: &Value, entity: &str, member: &str) -> Value {
    // The comparison reads a copy, apart from the entities the run wrote and the snapshot stores.
    let mut entities = entities.clone();
    for written in entities.as_array_mut().into_iter().flatten() {
        if written["id"] == entity
            && let Some(members) = written.as_object_mut()
        {
            members.shift_remove(member);
        }
    }
    entities
}

/// What a snapshot `stored` and the entities `written` disagree on, beyond the member `edge` names
/// when the case is an edge input, which then has to differ there.
fn disagreement(stored: &Value, written: &Value, edge: Option<&EdgeInput>) -> Option<String> {
    let Some(edge) = edge else {
        return entities_mismatch(stored, written);
    };
    if entities_mismatch(stored, written).is_none() {
        return Some(format!(
            "it no longer differs at `{}` of `{}`, so it is no edge input any more",
            edge.member, edge.entity
        ));
    }
    entities_mismatch(
        &without_member(stored, edge.entity, edge.member),
        &without_member(written, edge.entity, edge.member),
    )
    .map(|mismatch| format!("beyond {}: {mismatch}", edge.reason))
}

/// What migrating the mappings of one case gave.
enum CaseMigration {
    /// The case with each v4 mapping replaced by its migrated text, written into a folder of the
    /// test's own.
    Migrated(GoldenCase),
    /// A mapping of the case migrates to a form whose output differs, so the case writes other
    /// entities by design.
    Changed,
    /// A mapping of the case does not load, so the case writes nothing in either format.
    Unloadable,
}

/// Every case manifest of the corpus at `corpus`, in the order of their paths.
fn manifests(corpus: &Path) -> Vec<PathBuf> {
    let mut manifests = fs::read_dir(corpus)
        .unwrap()
        .map(|group| group.unwrap().path())
        .filter(|group| group.is_dir())
        .flat_map(|group| fs::read_dir(group).unwrap().map(|case| case.unwrap().path().join("manifest.json5")))
        .filter(|manifest| manifest.exists())
        .collect::<Vec<PathBuf>>();
    manifests.sort();
    manifests
}

/// `case` with each v4 mapping it names migrated exactly and written into `directory`.
fn migrated_case(case: &GoldenCase, directory: &Path) -> CaseMigration {
    let mut replaced = BTreeMap::new();
    for (index, written) in case.mapping_paths().into_iter().enumerate() {
        let path = case.directory().join(&written);
        let content = fs::read_to_string(&path).unwrap();
        match migrate(&content, &path, MigrationStyle::Exact) {
            Ok(Migration::AlreadyV5) => {}
            Ok(Migration::Migrated(migrated)) if migrated.changes_output() => return CaseMigration::Changed,
            Ok(Migration::Migrated(migrated)) => {
                let target = directory.join(format!("mapping-{index}.json5"));
                fs::write(&target, migrated.text()).unwrap();
                replaced.insert(written, target);
            }
            Err(MigrationError::Mapping(_)) => return CaseMigration::Unloadable,
            Err(error) => panic!("golden case `{}`: `{written}` cannot be migrated: {error}", case.name().display()),
        }
    }
    CaseMigration::Migrated(case.with_mappings(&replaced))
}

#[test]
fn every_golden_case_migrated_to_v5_writes_the_entities_its_snapshots_record() {
    let corpus = Path::new(CORPUS).canonicalize().unwrap();
    let mut skipped = Vec::new();
    let mut failures = Vec::new();
    for manifest in manifests(&corpus) {
        let case = GoldenCase::read(&corpus, &manifest);
        let directory = TempDir::new().unwrap();
        let migrated = match migrated_case(&case, directory.path()) {
            CaseMigration::Migrated(migrated) => migrated,
            CaseMigration::Changed => {
                skipped.push(case.name().display().to_string());
                continue;
            }
            CaseMigration::Unloadable => continue,
        };
        for &history in case.histories() {
            for representation in REPRESENTATIONS {
                let view = View { history, representation };
                let name = view.snapshot_name();
                let written = serde_json::to_value(run_view(&migrated, view).entities).unwrap();
                let edge = EDGE_INPUTS.iter().find(|edge| case.name() == Path::new(edge.case));
                if let Some(stored) = stored_value(&case, &name)
                    && let Some(mismatch) = disagreement(&stored, &written, edge)
                {
                    failures.push(format!("golden case `{}`, snapshot `{name}`: {mismatch}", case.name().display()));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "migrated cases write other entities than their snapshots record:\n{}\nskipped for a `changed` finding: {skipped:?}\nedge inputs: {:?}",
        failures.join("\n"),
        EDGE_INPUTS.iter().map(|edge| edge.case).collect::<Vec<&str>>()
    );
}
