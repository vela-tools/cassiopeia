use crate::{
    end_to_end::{
        golden::case::GoldenCase,
        harness::{RunFolders, RunOutcome, RunStop, run_manifest},
    },
    error::PipelineError,
    pipeline_config::ExtractionParallelism,
};
use cassiopeia_common::{representation::NgsiLdRepresentation, store_kind::StoreKind};
use cassiopeia_diagnostic::{code::diagnostic_code::DiagnosticCode, context_field::ContextField};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use temp_dir::TempDir;

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunEnding {
    /// It ran to its end.
    Completed,
    /// It failed.
    Failed,
}

/// One entity a run wrote, by its `id`, and the `@context` it was written with, `null` for none.
#[derive(Debug, PartialEq)]
struct ResolvedEntity {
    id: Value,
    context: Value,
}

/// One schema diagnostic a run reported, which names the schema, the type and the first entity it is
/// about, and counts the entities.
#[derive(Debug, PartialEq)]
struct SchemaDiagnostic {
    code: DiagnosticCode,
    headline: String,
    occurrences: u64,
    defining: Vec<ContextField>,
}

/// What one golden run resolved for the entities it wrote, beyond their bodies: the file each went
/// to, the `@context` each was written with, and the schemas each was checked against.
#[derive(Debug, PartialEq)]
pub(crate) struct Resolution {
    /// How the run ended.
    ending: RunEnding,
    /// Every file the run wrote, by name, with each entity it lists, in its order.
    files: BTreeMap<PathBuf, Vec<ResolvedEntity>>,
    /// Every schema diagnostic the run reported, ordered by code and headline.
    schemas: Vec<SchemaDiagnostic>,
}

/// Runs `case` once, in its current state and the normalized representation, resolving the
/// `@context` of each entity template from the catalog in `schemas` under the `default` mode and
/// checking each entity against the schemas the catalog holds for it under the `warn` mode, and
/// records what the run resolved.
pub(crate) fn run_resolution(case: &GoldenCase, schemas: &Path) -> Resolution {
    let directory = TempDir::new().unwrap();
    let root = directory.path();
    let folders = RunFolders {
        schemas: schemas.to_path_buf(),
        cursors: root.join("cursors"),
        output: root.join("out"),
        temporary: root.join("tmp"),
    };
    let manifest = case.manifest_with_output(json!({
        "target": "file",
        "directory": folders.output,
        "representation": NgsiLdRepresentation::Normalized,
        "context": "default",
        "validation": { "mode": "warn" },
    }));
    let (result, outcome) = run_manifest(StoreKind::DashMap, &manifest, folders, ExtractionParallelism::Sequential, RunStop::never());
    Resolution::new(&result, outcome)
}

impl Resolution {
    /// What a run that ended with `result` resolved, as `outcome` records it.
    fn new(result: &Result<(), PipelineError>, outcome: RunOutcome) -> Resolution {
        let ending = match result {
            Ok(()) => RunEnding::Completed,
            Err(_) => RunEnding::Failed,
        };
        let files = outcome.files.into_iter().map(|(name, content)| (name, resolved_entities(&content))).collect();
        let mut schemas: Vec<SchemaDiagnostic> = outcome
            .diagnostics
            .into_iter()
            .filter(|diagnostic| matches!(diagnostic.code, DiagnosticCode::Schema(_)))
            .map(|diagnostic| SchemaDiagnostic {
                code: diagnostic.code,
                headline: diagnostic.headline,
                occurrences: diagnostic.occurrences,
                defining: diagnostic.defining,
            })
            .collect();
        schemas.sort_by(|left, right| (left.code, &left.headline).cmp(&(right.code, &right.headline)));
        Resolution { ending, files, schemas }
    }

    /// Where `written` first departs from this resolution, or `None` when the two agree.
    pub(crate) fn first_difference(&self, written: &Resolution) -> Option<String> {
        if self.ending != written.ending {
            return Some(format!("the run ended {:?}, where {:?} was expected", written.ending, self.ending));
        }
        if !self.files.keys().eq(written.files.keys()) {
            return Some(format!(
                "it wrote the files {:?}, where {:?} were expected",
                written.files.keys().collect::<Vec<&PathBuf>>(),
                self.files.keys().collect::<Vec<&PathBuf>>()
            ));
        }
        self.files
            .iter()
            .zip(written.files.values())
            .find_map(|((name, expected), entities)| {
                (expected != entities).then(|| format!("file `{}` lists {entities:?}, where {expected:?} was expected", name.display()))
            })
            .or_else(|| {
                (self.schemas != written.schemas).then(|| {
                    format!(
                        "it reported the schema diagnostics {:?}, where {:?} were expected",
                        written.schemas, self.schemas
                    )
                })
            })
    }
}

/// Each entity the entity file `content` lists, in its order.
fn resolved_entities(content: &str) -> Vec<ResolvedEntity> {
    let Value::Array(entities) = serde_json::from_str(content).unwrap() else {
        panic!("an entity file holds an array of entities: {content}");
    };
    entities
        .into_iter()
        .map(|mut entity| ResolvedEntity {
            id: entity["id"].take(),
            context: entity["@context"].take(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::end_to_end::golden::resolution::{ResolvedEntity, resolved_entities};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    #[test]
    fn an_entity_file_resolves_to_each_entity_s_id_and_context_with_null_for_none() {
        let content = json!([
            { "id": "urn:ngsi-ld:T:1", "type": "T", "@context": "https://example.org/context.jsonld" },
            { "id": "urn:ngsi-ld:T:2", "type": "T" },
        ])
        .to_string();

        assert_eq!(
            resolved_entities(&content),
            [
                ResolvedEntity {
                    id: json!("urn:ngsi-ld:T:1"),
                    context: json!("https://example.org/context.jsonld"),
                },
                ResolvedEntity {
                    id: json!("urn:ngsi-ld:T:2"),
                    context: Value::Null,
                },
            ]
        );
    }
}
