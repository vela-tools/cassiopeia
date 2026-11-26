use crate::{error::PipelineError, stages::validation_report::SharedReport};
use cassiopeia_ngsi_ld::entity::NgsiLdEntity;
use cassiopeia_validator::{
    error::{Result as ValidatorResult, ValidatorError},
    report::ValidationReportEntry,
    schema_verdict::{SchemaVerdict, ValidationDiagnostics, ValidationOutcome},
};
use smallvec::SmallVec;
use std::sync::Arc;

/// Builds the pipeline error that aborts the run, recording the report entry of every schema the
/// entity failed first, so the report written at finalize captures the offender against each.
///
/// The error is that of the first schema the entity does not conform to, else the first schema that
/// does not exist. An outcome holding neither aborts nothing, so it yields `None`: a conformant entity
/// is always forwarded, and never reaches this path.
pub(crate) fn abort_error(verdict: ValidatorResult<ValidationOutcome>, entity: &NgsiLdEntity, report: Option<&SharedReport>) -> Option<PipelineError> {
    let outcome = match verdict {
        Err(error) => return Some(PipelineError::Validation(error)),
        Ok(outcome) => outcome,
    };
    let mut entries: SmallVec<[ValidationReportEntry; 1]> = SmallVec::new();
    let mut nonconformance = None;
    let mut absent = None;
    for check in outcome.into_checks() {
        match check.verdict() {
            SchemaVerdict::Nonconformant => {
                let error = nonconformance_error(check.into_diagnostics(), entity, &mut entries);
                nonconformance.get_or_insert(error);
            }
            SchemaVerdict::Absent => {
                absent.get_or_insert_with(|| Arc::clone(check.schema()));
            }
            SchemaVerdict::Conformant => {}
        }
    }
    if let Some(report) = report {
        report.record(entries);
    }
    nonconformance.or_else(|| {
        absent.map(|schema| PipelineError::ValidationSchemaMissing {
            // Pipeline errors own their context after the borrowed entity is dropped.
            entity_id: entity.id.clone(),
            entity_type: entity.entity_type.clone(),
            schema,
        })
    })
}

/// Converts the diagnostics of one schema an entity failed into the pipeline error, gathering their
/// structured entry into `entries` when they carry one.
fn nonconformance_error(diagnostics: ValidationDiagnostics, entity: &NgsiLdEntity, entries: &mut SmallVec<[ValidationReportEntry; 1]>) -> PipelineError {
    match diagnostics {
        ValidationDiagnostics::Errors { error } => PipelineError::Validation(*error),
        ValidationDiagnostics::Report { error, entry } => {
            entries.push(entry);
            PipelineError::Validation(*error)
        }
        ValidationDiagnostics::None => PipelineError::Validation(ValidatorError::MissingDiagnostics {
            // This error crosses the stage boundary and therefore owns the entity's identity.
            entity_id: entity.id.clone(),
            entity_type: entity.entity_type.clone(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        error::PipelineError,
        stages::{validation_abort::abort_error, validation_report::SharedReport},
    };
    use cassiopeia_ngsi_ld::entity::{NgsiLdEntity, name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use cassiopeia_reporter::backend::noop::NoopReporter;
    use cassiopeia_validator::{
        error::ValidatorError,
        report::ValidationReportEntry,
        schema_check::SchemaCheck,
        schema_location::SchemaLocation,
        schema_verdict::{ValidationDiagnostics, ValidationOutcome},
        schema_violations::SchemaViolations,
    };
    use jsonschema::Validator as JsonSchemaValidator;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use std::{fs, path::PathBuf, sync::Arc};
    use temp_dir::TempDir;

    fn entity() -> NgsiLdEntity {
        NgsiLdEntity::new("urn:ngsi-ld:Sensor:1".parse::<NgsiLdUri>().unwrap(), NameBuf::new("Sensor").unwrap().into())
    }

    fn schema(file: &str) -> Arc<SchemaLocation> {
        Arc::new(SchemaLocation::Folder(PathBuf::from(file)))
    }

    /// The check that the entity fails `schema`, with a report entry.
    fn failed(schema: &Arc<SchemaLocation>) -> SchemaCheck {
        let validator = JsonSchemaValidator::new(&json!({"type": "object", "required": ["temperature"]})).unwrap();
        let entity = entity();
        SchemaCheck::nonconformant(
            Arc::clone(schema),
            ValidationDiagnostics::Report {
                error: Box::new(ValidatorError::ValidationFailed {
                    entity_id: entity.id.clone(),
                    entity_type: entity.entity_type.clone(),
                    schema: Arc::clone(schema),
                    violations: SchemaViolations::collect(&validator, &json!({})),
                }),
                entry: ValidationReportEntry {
                    entity_id: entity.id,
                    entity_type: entity.entity_type,
                    schema: Arc::clone(schema),
                    evaluation: json!({"valid": false}),
                },
            },
        )
    }

    #[test]
    fn an_absent_schema_abort_names_the_failing_entity_and_the_schema() {
        let error = abort_error(
            Ok(ValidationOutcome::new([SchemaCheck::absent(schema("/schemas/Sensor.json"))])),
            &entity(),
            None,
        );

        let Some(PipelineError::ValidationSchemaMissing {
            entity_id,
            entity_type,
            schema,
        }) = error
        else {
            panic!("expected a missing-schema abort");
        };
        assert_eq!(entity_id.to_string(), "urn:ngsi-ld:Sensor:1");
        assert_eq!(entity_type.to_string(), "Sensor");
        assert_eq!(schema.to_string(), "/schemas/Sensor.json");
    }

    #[test]
    fn a_nonconformance_without_diagnostics_names_the_failing_entity() {
        let error = abort_error(
            Ok(ValidationOutcome::new([SchemaCheck::nonconformant(
                schema("/schemas/Sensor.json"),
                ValidationDiagnostics::None,
            )])),
            &entity(),
            None,
        );

        let Some(PipelineError::Validation(ValidatorError::MissingDiagnostics { entity_id, entity_type })) = error else {
            panic!("expected a missing-diagnostics failure");
        };
        assert_eq!(entity_id.to_string(), "urn:ngsi-ld:Sensor:1");
        assert_eq!(entity_type.to_string(), "Sensor");
    }

    #[test]
    fn an_abort_records_every_failed_schema_and_names_the_first_nonconformance_before_an_absent_schema() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("report.json");
        let report = SharedReport::new(path.clone());
        let outcome = ValidationOutcome::new([
            SchemaCheck::absent(schema("/schemas/A.json")),
            failed(&schema("/schemas/B.json")),
            failed(&schema("/schemas/C.json")),
        ]);

        let error = abort_error(Ok(outcome), &entity(), Some(&report));
        report.release(&NoopReporter::new());

        let Some(PipelineError::Validation(ValidatorError::ValidationFailed { schema, .. })) = error else {
            panic!("expected the first nonconformance");
        };
        assert_eq!(schema.to_string(), "/schemas/B.json");
        let written: JsonValue = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written["failures"][0]["schema"], json!("/schemas/B.json"));
        assert_eq!(written["failures"][1]["schema"], json!("/schemas/C.json"));
        assert_eq!(written["failedEntities"], json!(1));
    }

    #[test]
    fn an_outcome_no_schema_finds_fault_with_aborts_nothing() {
        assert!(
            abort_error(
                Ok(ValidationOutcome::new([SchemaCheck::conformant(schema("/schemas/A.json"))])),
                &entity(),
                None
            )
            .is_none()
        );
    }
}
