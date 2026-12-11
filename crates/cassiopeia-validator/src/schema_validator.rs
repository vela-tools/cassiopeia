use crate::{
    entity_check::EntityCheck,
    error::{Result, ValidatorError},
    required_members::RequiredMembers,
    retriever::FileRetriever,
    schema_check::SchemaCheck,
    schema_file::load_schema,
    schema_location::{SchemaLocation, locations},
    schema_validator_config::SchemaValidatorConfig,
    schema_verdict::{DiagnosticsLevel, ValidationOutcome},
    validator::Validator,
};
use cassiopeia_common::representation::NgsiLdRepresentation;
use cassiopeia_ngsi_ld::{
    entity::{NgsiLdEntity, entity_types::EntityTypes, representation::NgsiLdSerializable},
    typings::Typings,
};
use dashmap::DashMap;
use foldhash::fast::RandomState;
use jsonschema::Validator as JsonSchemaValidator;
use rayon::prelude::*;
use smallvec::SmallVec;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

/// The schemas one entity is checked against, in order of precedence, each with its compiled
/// validator, or `None` for a schema that does not exist.
type ResolvedSchemas = SmallVec<[(Arc<SchemaLocation>, Option<Arc<JsonSchemaValidator>>); 1]>;

/// A JSON Schema validator for NGSI-LD entities.
///
/// Each entity is serialized to JSON and checked against the schemas of each typing its entity
/// templates declare: the custom schema of the typing's types when the run requested one, else the
/// schema of each Smart Data Model it follows at `<schemas_folder>/<repository>/<Model>.json`, else
/// `<schemas_folder>/<FirstType>.json`. A schema
/// file that does not exist yields
/// [`SchemaVerdict::Absent`](crate::schema_verdict::SchemaVerdict::Absent), so validation is opt-in.
/// Compiled schemas are cached in a lock-free [`DashMap`], so [`check`](Validator::check) is safe to
/// call from many threads at once. Both caches are keyed by a schema file the run's configuration and
/// mappings name, so they hash with `foldhash` rather than the standard library's `SipHash`: the keys
/// are trusted configuration, and every entity probes them.
#[derive(Clone)]
pub struct SchemaValidator {
    /// Compiled validators, cached by schema file on first use.
    validators: Arc<DashMap<PathBuf, Arc<JsonSchemaValidator>, RandomState>>,
    /// Schema files found not to exist, so their absence is not re-checked on disk.
    missing_schemas: Arc<DashMap<PathBuf, (), RandomState>>,
    /// Directory holding the JSON Schema files.
    schemas_folder: Arc<Path>,
    /// The explicit schema file for each entity type that requested a custom one.
    custom_schemas: HashMap<EntityTypes, PathBuf>,
    /// The NGSI-LD representation entities are serialized in before validation.
    representation: NgsiLdRepresentation,
}

impl SchemaValidator {
    /// Builds a validator from its configuration.
    #[must_use]
    pub fn new(config: SchemaValidatorConfig) -> SchemaValidator {
        SchemaValidator {
            validators: Arc::new(DashMap::with_hasher(RandomState::default())),
            missing_schemas: Arc::new(DashMap::with_hasher(RandomState::default())),
            schemas_folder: Arc::from(config.schemas_folder),
            custom_schemas: config.custom_schemas,
            representation: config.representation,
        }
    }

    /// The ordered `$ref` resolution roots for an explicit custom schema: its own directory first, so
    /// a schema can reference a sibling definition file, then the shared schemas folder for common or
    /// Smart Data Model references.
    fn explicit_roots(&self, schema_path: &Path) -> Vec<Arc<Path>> {
        let mut roots = Vec::with_capacity(2);
        if let Some(parent) = schema_path.parent() {
            roots.push(Arc::from(parent));
        }
        roots.push(Arc::clone(&self.schemas_folder));
        roots
    }

    /// The schemas `entity` is checked against, each compiled on first use.
    ///
    /// # Errors
    /// Returns the first error a schema fails to load with, as [`get_or_load_validator`] does.
    ///
    /// [`get_or_load_validator`]: SchemaValidator::get_or_load_validator
    fn resolve(&self, entity: &NgsiLdEntity) -> Result<ResolvedSchemas> {
        locations(entity, &self.schemas_folder, &self.custom_schemas)
            .into_iter()
            .map(|location| {
                let validator = self.get_or_load_validator(&entity.entity_type, &location)?;
                Ok((Arc::new(location), validator))
            })
            .collect()
    }

    /// Returns the cached validator for the schema at `location`, compiling it on first use, for an
    /// entity of `entity_type`.
    ///
    /// Yields `Ok(None)` when a Smart Data Model's or the folder root's schema file does not exist:
    /// the file is recorded as missing so the absence is not re-checked on disk. An explicitly
    /// requested schema that is absent is a [`ValidatorError::CustomSchemaMissing`] rather than a
    /// tolerated absence. A present-but-broken schema (unreadable, unparseable, null, or
    /// uncompilable) is an error every time rather than a silent skip.
    fn get_or_load_validator(&self, entity_type: &EntityTypes, location: &SchemaLocation) -> Result<Option<Arc<JsonSchemaValidator>>> {
        let path = location.path();
        if let Some(validator) = self.validators.get(path) {
            return Ok(Some(Arc::clone(&validator)));
        }
        if self.missing_schemas.contains_key(path) {
            return Ok(None);
        }

        let roots = match location {
            SchemaLocation::Custom(path) => {
                if !path.exists() {
                    return Err(ValidatorError::CustomSchemaMissing {
                        // The error owns its context after the borrowed type and location are released.
                        entity_type: entity_type.clone(),
                        path: path.clone(),
                    });
                }
                self.explicit_roots(path)
            }
            SchemaLocation::Model { path, .. } | SchemaLocation::Folder(path) => {
                if !path.exists() {
                    // The cache key must own the path; cloning it once per unseen schema is unavoidable.
                    self.missing_schemas.insert(path.clone(), ());
                    return Ok(None);
                }
                vec![Arc::clone(&self.schemas_folder)]
            }
        };

        let schema = load_schema(path)?;
        let validator = jsonschema::options()
            // Each compiled validator owns a retriever rooted at the paths this schema resolves against.
            .with_retriever(FileRetriever::rooted(roots))
            .with_base_uri("http://localhost/")
            .build(&schema)
            .map_err(|source| ValidatorError::CompileValidator {
                source: Box::new(source),
                // The returned error owns its context after this borrowed type is released.
                entity_type: entity_type.clone(),
            })?;

        let validator = Arc::new(validator);
        // The cache key must own the path; cloning it once per compiled schema is unavoidable.
        self.validators.insert(path.to_path_buf(), Arc::clone(&validator));

        Ok(Some(validator))
    }

    /// Checks one entity against its already-resolved schemas, one check per schema, reporting a
    /// schema that does not exist as absent.
    ///
    /// Taking the schemas as an argument is what lets a batch resolve once per distinct set of
    /// typings instead of once per entity: the compiled validators are immutable once built
    /// and every entity of a run names the same handful of schemas, so the per-entity probe was
    /// contending on one shard for an answer that never changes. The entity is serialized once, and
    /// only when some schema exists.
    fn check_against(
        &self,
        entity: &NgsiLdEntity,
        schemas: &[(Arc<SchemaLocation>, Option<Arc<JsonSchemaValidator>>)],
        diagnostics_level: DiagnosticsLevel,
        required: RequiredMembers,
    ) -> Result<ValidationOutcome> {
        if schemas.iter().all(|(_, validator)| validator.is_none()) {
            return Ok(ValidationOutcome::new(
                schemas.iter().map(|(schema, _)| SchemaCheck::absent(Arc::clone(schema))),
            ));
        }

        let entity_value = entity.to_json(self.representation).map_err(|source| ValidatorError::SerializeEntity {
            source,
            // The error owns its context after the borrowed entity is released.
            entity_type: entity.entity_type.clone(),
        })?;
        let mut check = EntityCheck::new(entity, &entity_value);
        let checks = schemas
            .iter()
            .map(|(schema, validator)| match validator {
                Some(validator) => check.against(schema, validator, diagnostics_level, required),
                None => Ok(SchemaCheck::absent(Arc::clone(schema))),
            })
            .collect::<Result<SmallVec<[SchemaCheck; 1]>>>()?;
        Ok(ValidationOutcome::new(checks).carrying(check.into_carried()))
    }

    /// Resolves the schemas of every distinct set of typings in a batch, once per set.
    ///
    /// A set whose resolution errors is omitted: [`ValidatorError`] is not `Clone`, so the failure
    /// cannot be fanned out from the table and those entities fall back to the per-entity path, which
    /// produces the same error for each of them.
    fn schemas_for_batch<'a>(&self, entities: &'a [NgsiLdEntity]) -> Vec<(&'a Typings, ResolvedSchemas)> {
        let mut resolved: Vec<(&Typings, ResolvedSchemas)> = Vec::new();
        for entity in entities {
            if resolved.iter().any(|(typings, _)| **typings == entity.typings) {
                continue;
            }
            if let Ok(schemas) = self.resolve(entity) {
                resolved.push((&entity.typings, schemas));
            }
        }
        resolved
    }
}

impl Validator for SchemaValidator {
    fn check(&self, entity: &NgsiLdEntity, diagnostics_level: DiagnosticsLevel, required: RequiredMembers) -> Result<ValidationOutcome> {
        self.check_against(entity, &self.resolve(entity)?, diagnostics_level, required)
    }

    fn validate_batch(&self, entities: &[NgsiLdEntity], diagnostics: DiagnosticsLevel, required: RequiredMembers) -> Vec<Result<ValidationOutcome>> {
        let resolved = self.schemas_for_batch(entities);
        entities
            .par_iter()
            .map(|entity| {
                match resolved.iter().find(|(typings, _)| **typings == entity.typings) {
                    Some((_, schemas)) => self.check_against(entity, schemas, diagnostics, required),
                    // A set absent from the table failed to resolve; the per-entity path reports that
                    // failure for each of its entities unchanged.
                    None => self.check(entity, diagnostics, required),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        error::ValidatorError,
        required_members::RequiredMembers,
        schema_check::SchemaCheck,
        schema_file::SchemaFileError,
        schema_validator::SchemaValidator,
        schema_validator_config::SchemaValidatorConfig,
        schema_verdict::{DiagnosticsLevel, SchemaVerdict, ValidationDiagnostics, ValidationOutcome},
        validator::Validator,
    };
    use cassiopeia_common::representation::NgsiLdRepresentation;
    use cassiopeia_ngsi_ld::{
        data_models::DataModels,
        entity::{
            NgsiLdEntity,
            attribute::{NgsiLdAttribute, NgsiLdAttributeWrapper, property::NgsiLdProperty},
            entity_types::EntityTypes,
            name::NameBuf,
            ngsi_ld_uri::NgsiLdUri,
        },
        qualified_data_model::QualifiedDataModel,
        typing::Typing,
        typings::Typings,
        value::types::Value,
    };
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{collections::HashMap, error::Error as StdError, fs, iter, path::PathBuf, str::FromStr, sync::Arc};
    use tempfile::TempDir;
    use vec1::Vec1;

    fn validator(folder: PathBuf) -> SchemaValidator {
        validator_with_custom_schemas(folder, HashMap::new())
    }

    fn validator_with_custom_schemas(folder: PathBuf, custom_schemas: HashMap<EntityTypes, PathBuf>) -> SchemaValidator {
        SchemaValidator::new(SchemaValidatorConfig {
            schemas_folder: folder,
            custom_schemas,
            representation: NgsiLdRepresentation::Normalized,
        })
    }

    /// The diagnostics of the one check an outcome holds.
    fn diagnostics(outcome: ValidationOutcome) -> ValidationDiagnostics {
        let mut checks = outcome.into_checks();
        let check = checks.next().expect("a check");
        assert!(checks.next().is_none(), "one check");
        check.into_diagnostics()
    }

    /// Writes the schema of the Smart Data Model `model` into `directory`, requiring `member`.
    fn model_schema(directory: &TempDir, model: &str, member: &str) {
        let (repository, name) = model.split_once('/').unwrap();
        fs::create_dir_all(directory.path().join(repository)).unwrap();
        fs::write(
            directory.path().join(repository).join(format!("{name}.json")),
            json!({"type": "object", "required": [member]}).to_string(),
        )
        .unwrap();
    }

    /// An entity of `entity_type` following `models`, holding the Properties `members`.
    fn following(entity_type: &str, id: &str, models: &[&str], members: &[&str]) -> NgsiLdEntity {
        let mut followed = entity(entity_type, id);
        followed.typings = Typings::of(Arc::new(Typing::new(
            NameBuf::new(entity_type).unwrap().into(),
            DataModels::from(Vec1::try_from_vec(models.iter().map(|model| QualifiedDataModel::from_str(model).unwrap()).collect()).unwrap()),
        )));
        for member in members {
            followed.attributes.insert(
                NameBuf::new(*member).unwrap(),
                NgsiLdAttributeWrapper::single(NgsiLdAttribute::Property(NgsiLdProperty::new(Value::try_from(json!(1)).unwrap()))),
            );
        }
        followed
    }

    /// The schema, verdict and, when it carries one, report entry schema of each check of an outcome.
    fn checked(outcome: ValidationOutcome) -> Vec<(String, SchemaVerdict, Option<String>)> {
        outcome
            .into_checks()
            .map(|check| {
                let schema = check.schema().to_string();
                let verdict = check.verdict();
                let entry = match check.into_diagnostics() {
                    ValidationDiagnostics::Report { entry, .. } => Some(entry.schema.to_string()),
                    ValidationDiagnostics::None | ValidationDiagnostics::Errors { .. } => None,
                };
                (schema, verdict, entry)
            })
            .collect()
    }

    fn entity(entity_type: &str, id: &str) -> NgsiLdEntity {
        NgsiLdEntity::new(id.parse::<NgsiLdUri>().unwrap(), NameBuf::new(entity_type).unwrap().into())
    }

    /// A `Sensor` entity whose `pm10` property holds `pm10`.
    fn sensor_reading(pm10: serde_json::Value) -> NgsiLdEntity {
        let mut sensor = entity("Sensor", "urn:ngsi-ld:Sensor:1");
        sensor.attributes.insert(
            NameBuf::new("pm10").unwrap(),
            NgsiLdAttributeWrapper::single(NgsiLdAttribute::Property(NgsiLdProperty::new(Value::try_from(pm10).unwrap()))),
        );
        sensor
    }

    /// A validator over a key-values `Sensor` schema that requires `dateObserved` and `location`, and
    /// `pm10` to be a number, in the folder `directory`.
    fn requiring_validator(directory: &TempDir) -> SchemaValidator {
        fs::write(
            directory.path().join("Sensor.json"),
            r#"{"type": "object", "properties": {"pm10": {"type": "number"}}, "required": ["id", "type", "dateObserved", "location"]}"#,
        )
        .unwrap();
        SchemaValidator::new(SchemaValidatorConfig {
            schemas_folder: directory.path().to_path_buf(),
            custom_schemas: HashMap::new(),
            representation: NgsiLdRepresentation::Simplified,
        })
    }

    /// The names of the members an outcome carries.
    fn carried(outcome: &mut ValidationOutcome) -> Vec<String> {
        outcome.take_carried().members().map(ToString::to_string).collect()
    }

    #[test]
    fn an_entity_type_without_a_schema_is_absent() {
        let directory = TempDir::new().unwrap();
        let validator = validator(directory.path().to_path_buf());

        let outcome = validator
            .check(&entity("Unknown", "urn:ngsi-ld:Unknown:1"), DiagnosticsLevel::None, RequiredMembers::Decided)
            .unwrap();

        assert_eq!(outcome.verdict(), SchemaVerdict::Absent);
    }

    #[test]
    fn an_entity_meeting_its_schema_is_conformant() {
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("Sensor.json"), r#"{"type": "object", "required": ["id", "type"]}"#).unwrap();
        let validator = validator(directory.path().to_path_buf());

        let outcome = validator
            .check(&entity("Sensor", "urn:ngsi-ld:Sensor:1"), DiagnosticsLevel::Report, RequiredMembers::Decided)
            .unwrap();

        assert_eq!(outcome.verdict(), SchemaVerdict::Conformant);
        assert!(matches!(diagnostics(outcome), ValidationDiagnostics::None));
    }

    #[test]
    fn an_entity_following_a_model_is_checked_against_the_model_s_schema_under_its_repository() {
        // `sdm download` writes catalog schemas at `<folder>/<repository>/<Model>.json`; an entity
        // following the model must be checked against the schema there, not at the root.
        let directory = TempDir::new().unwrap();
        model_schema(&directory, "dataModel.Building/Building", "height");
        fs::write(directory.path().join("Building.json"), r#"{"type": "object"}"#).unwrap();
        let validator = validator(directory.path().to_path_buf());

        let outcome = validator
            .check(
                &following("Building", "urn:ngsi-ld:Building:1", &["dataModel.Building/Building"], &[]),
                DiagnosticsLevel::Errors,
                RequiredMembers::Decided,
            )
            .unwrap();

        assert_eq!(outcome.verdict(), SchemaVerdict::Nonconformant);
        let ValidationDiagnostics::Errors { error } = diagnostics(outcome) else {
            panic!("expected error diagnostics");
        };
        assert!(error.to_string().contains("the schema of 'dataModel.Building/Building'"), "{error}");
    }

    #[test]
    fn an_entity_following_two_models_is_reported_once_per_schema_it_fails_in_model_order() {
        let directory = TempDir::new().unwrap();
        model_schema(&directory, "dataModel.Building/Building", "height");
        model_schema(&directory, "dataModel.PointOfInterest/PointOfInterest", "category");
        let validator = validator(directory.path().to_path_buf());
        let models = ["dataModel.Building/Building", "dataModel.PointOfInterest/PointOfInterest"];

        let one_fails = validator
            .check(
                &following("Building", "urn:ngsi-ld:Building:1", &models, &["height"]),
                DiagnosticsLevel::Report,
                RequiredMembers::Decided,
            )
            .unwrap();
        let both_fail = validator
            .check(
                &following("Building", "urn:ngsi-ld:Building:2", &models, &[]),
                DiagnosticsLevel::Report,
                RequiredMembers::Decided,
            )
            .unwrap();

        assert_eq!(
            checked(one_fails),
            [
                ("dataModel.Building/Building".to_owned(), SchemaVerdict::Conformant, None),
                (
                    "dataModel.PointOfInterest/PointOfInterest".to_owned(),
                    SchemaVerdict::Nonconformant,
                    Some("dataModel.PointOfInterest/PointOfInterest".to_owned())
                ),
            ]
        );
        assert_eq!(
            checked(both_fail),
            [
                (
                    "dataModel.Building/Building".to_owned(),
                    SchemaVerdict::Nonconformant,
                    Some("dataModel.Building/Building".to_owned())
                ),
                (
                    "dataModel.PointOfInterest/PointOfInterest".to_owned(),
                    SchemaVerdict::Nonconformant,
                    Some("dataModel.PointOfInterest/PointOfInterest".to_owned())
                ),
            ]
        );
    }

    #[test]
    fn a_missing_schema_beside_one_the_entity_conforms_to_is_absent() {
        let directory = TempDir::new().unwrap();
        model_schema(&directory, "dataModel.Building/Building", "height");
        let validator = validator(directory.path().to_path_buf());

        let outcome = validator
            .check(
                &following(
                    "Building",
                    "urn:ngsi-ld:Building:1",
                    &["dataModel.Building/Building", "dataModel.Nope/Building"],
                    &["height"],
                ),
                DiagnosticsLevel::None,
                RequiredMembers::Decided,
            )
            .unwrap();

        assert_eq!(outcome.verdict(), SchemaVerdict::Absent);
        assert_eq!(
            outcome.checks().iter().map(SchemaCheck::verdict).collect::<Vec<_>>(),
            [SchemaVerdict::Conformant, SchemaVerdict::Absent]
        );
    }

    #[test]
    fn entities_of_one_type_following_different_models_are_each_checked_against_their_own_schema_alone() {
        let directory = TempDir::new().unwrap();
        model_schema(&directory, "dataModel.Building/Building", "height");
        model_schema(&directory, "dataModel.S4BLDG/Building", "floors");
        let validator = validator(directory.path().to_path_buf());
        let entities = vec![
            following("Building", "urn:ngsi-ld:Building:1", &["dataModel.Building/Building"], &["height"]),
            following("Building", "urn:ngsi-ld:Building:2", &["dataModel.S4BLDG/Building"], &["floors"]),
            following("Building", "urn:ngsi-ld:Building:3", &["dataModel.S4BLDG/Building"], &["height"]),
        ];

        let alone: Vec<SchemaVerdict> = entities
            .iter()
            .map(|entity| validator.check(entity, DiagnosticsLevel::None, RequiredMembers::Decided).unwrap().verdict())
            .collect();
        let batched: Vec<SchemaVerdict> = validator
            .validate_batch(&entities, DiagnosticsLevel::None, RequiredMembers::Decided)
            .into_iter()
            .map(|result| result.unwrap().verdict())
            .collect();

        let expected = [SchemaVerdict::Conformant, SchemaVerdict::Conformant, SchemaVerdict::Nonconformant];
        assert_eq!(alone, expected);
        assert_eq!(batched, expected);
    }

    #[test]
    fn a_custom_schema_for_the_type_overrides_the_models_and_is_named_by_its_path() {
        let directory = TempDir::new().unwrap();
        model_schema(&directory, "dataModel.Building/Building", "height");
        let custom = directory.path().join("own.schema.json");
        fs::write(&custom, r#"{"type": "object", "required": ["owner"]}"#).unwrap();
        let schema = custom.display().to_string();
        let entry_schema = custom.display().to_string();
        let validator = validator_with_custom_schemas(
            directory.path().to_path_buf(),
            HashMap::from([(EntityTypes::from(NameBuf::new("Building").unwrap()), custom)]),
        );

        let outcome = validator
            .check(
                &following("Building", "urn:ngsi-ld:Building:1", &["dataModel.Building/Building"], &[]),
                DiagnosticsLevel::Report,
                RequiredMembers::Decided,
            )
            .unwrap();

        assert_eq!(checked(outcome), [(schema, SchemaVerdict::Nonconformant, Some(entry_schema))]);
    }

    #[test]
    fn an_entity_missing_a_required_property_is_nonconformant() {
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("Sensor.json"), r#"{"type": "object", "required": ["temperature"]}"#).unwrap();
        let validator = validator(directory.path().to_path_buf());

        let outcome = validator
            .check(&entity("Sensor", "urn:ngsi-ld:Sensor:1"), DiagnosticsLevel::Report, RequiredMembers::Decided)
            .unwrap();

        assert_eq!(outcome.verdict(), SchemaVerdict::Nonconformant);
        let ValidationDiagnostics::Report { error, entry } = diagnostics(outcome) else {
            panic!("expected report diagnostics");
        };
        assert!(matches!(*error, ValidatorError::ValidationFailed { .. }));
        assert!(!entry.evaluation.is_null());
        assert_eq!(entry.schema.to_string(), directory.path().join("Sensor.json").display().to_string());
    }

    #[test]
    fn error_diagnostics_do_not_construct_a_report_entry() {
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("Sensor.json"), r#"{"type": "object", "required": ["temperature"]}"#).unwrap();
        let validator = validator(directory.path().to_path_buf());

        let outcome = validator
            .check(&entity("Sensor", "urn:ngsi-ld:Sensor:1"), DiagnosticsLevel::Errors, RequiredMembers::Decided)
            .unwrap();

        assert_eq!(outcome.verdict(), SchemaVerdict::Nonconformant);
        let ValidationDiagnostics::Errors { error } = diagnostics(outcome) else {
            panic!("expected error diagnostics without a report entry");
        };
        assert!(matches!(*error, ValidatorError::ValidationFailed { .. }));
    }

    #[test]
    fn a_null_schema_file_is_an_error() {
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("Sensor.json"), "null").unwrap();
        let validator = validator(directory.path().to_path_buf());

        let result = validator.check(&entity("Sensor", "urn:ngsi-ld:Sensor:1"), DiagnosticsLevel::None, RequiredMembers::Decided);

        assert!(matches!(result, Err(ValidatorError::SchemaFile(SchemaFileError::Null { .. }))));
    }

    #[test]
    fn an_explicit_local_custom_schema_is_applied() {
        // The schema lives at a path of the run's choosing, not the convention path; an entity is
        // checked against it purely because the type is listed in `custom_schemas`.
        let directory = TempDir::new().unwrap();
        let schema_path = directory.path().join("exoplanet.schema.json");
        fs::write(&schema_path, r#"{"type": "object", "required": ["mass"]}"#).unwrap();
        let custom = HashMap::from([(EntityTypes::from(NameBuf::new("ExoPlanet").unwrap()), schema_path)]);
        let validator = validator_with_custom_schemas(directory.path().to_path_buf(), custom);

        let outcome = validator
            .check(
                &entity("ExoPlanet", "urn:ngsi-ld:ExoPlanet:1"),
                DiagnosticsLevel::None,
                RequiredMembers::Decided,
            )
            .unwrap();

        assert_eq!(outcome.verdict(), SchemaVerdict::Nonconformant);
    }

    #[test]
    fn a_missing_explicit_schema_is_an_error() {
        // A convention-absent schema is `Absent`; an explicitly requested one that is absent aborts.
        let directory = TempDir::new().unwrap();
        let custom = HashMap::from([(EntityTypes::from(NameBuf::new("ExoPlanet").unwrap()), directory.path().join("nonexistent.json"))]);
        let validator = validator_with_custom_schemas(directory.path().to_path_buf(), custom);

        let result = validator.check(
            &entity("ExoPlanet", "urn:ngsi-ld:ExoPlanet:1"),
            DiagnosticsLevel::None,
            RequiredMembers::Decided,
        );

        assert!(matches!(result, Err(ValidatorError::CustomSchemaMissing { .. })));
    }

    #[test]
    fn an_explicit_schema_overrides_the_convention_file() {
        // The convention file at the folder root is lax; the explicit schema is strict. The explicit
        // one is what applies, so a bare entity is nonconformant rather than conformant.
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("ExoPlanet.json"), r#"{"type": "object"}"#).unwrap();
        let strict = directory.path().join("strict.schema.json");
        fs::write(&strict, r#"{"type": "object", "required": ["mass"]}"#).unwrap();
        let custom = HashMap::from([(EntityTypes::from(NameBuf::new("ExoPlanet").unwrap()), strict)]);
        let validator = validator_with_custom_schemas(directory.path().to_path_buf(), custom);

        let outcome = validator
            .check(
                &entity("ExoPlanet", "urn:ngsi-ld:ExoPlanet:1"),
                DiagnosticsLevel::None,
                RequiredMembers::Decided,
            )
            .unwrap();

        assert_eq!(outcome.verdict(), SchemaVerdict::Nonconformant);
    }

    #[test]
    fn an_explicit_schema_resolves_a_sibling_ref() {
        // The schema references `./defs.json`, present only in the schema's own directory and not in
        // the shared schemas folder, so it must resolve via the schema-dir root ahead of the folder.
        let schema_dir = TempDir::new().unwrap();
        let schemas_folder = TempDir::new().unwrap();
        fs::write(
            schema_dir.path().join("exoplanet.schema.json"),
            r#"{"type": "object", "required": ["mass"], "properties": {"mass": {"$ref": "defs.json"}}}"#,
        )
        .unwrap();
        fs::write(schema_dir.path().join("defs.json"), r#"{"type": "number"}"#).unwrap();
        let custom = HashMap::from([(
            EntityTypes::from(NameBuf::new("ExoPlanet").unwrap()),
            schema_dir.path().join("exoplanet.schema.json"),
        )]);
        let validator = validator_with_custom_schemas(schemas_folder.path().to_path_buf(), custom);

        // The schema compiled (the sibling `$ref` resolved) and its `mass` requirement was applied.
        let outcome = validator
            .check(
                &entity("ExoPlanet", "urn:ngsi-ld:ExoPlanet:1"),
                DiagnosticsLevel::None,
                RequiredMembers::Decided,
            )
            .unwrap();

        assert_eq!(outcome.verdict(), SchemaVerdict::Nonconformant);
    }

    /// The messages of `error` and of every error beneath it, joined.
    fn chain(error: &(dyn StdError + 'static)) -> String {
        iter::successors(Some(error), |&error| error.source())
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(": ")
    }

    /// Checks an `ExoPlanet` entity against a custom schema whose `label` property is `reference`.
    fn check_with_label_reference(reference: &str) -> Result<ValidationOutcome, ValidatorError> {
        let schema_dir = TempDir::new().unwrap();
        let schemas_folder = TempDir::new().unwrap();
        let schema = json!({"type": "object", "properties": {"label": {"$ref": reference}}});
        fs::write(schema_dir.path().join("exoplanet.schema.json"), schema.to_string()).unwrap();
        let custom = HashMap::from([(
            EntityTypes::from(NameBuf::new("ExoPlanet").unwrap()),
            schema_dir.path().join("exoplanet.schema.json"),
        )]);
        let validator = validator_with_custom_schemas(schemas_folder.path().to_path_buf(), custom);

        validator.check(
            &entity("ExoPlanet", "urn:ngsi-ld:ExoPlanet:1"),
            DiagnosticsLevel::Errors,
            RequiredMembers::Decided,
        )
    }

    #[cfg(unix)]
    #[test]
    fn a_custom_schema_referring_to_a_file_outside_the_schema_folders_does_not_compile() {
        // The reference holds two slashes after the host, because the absolute path begins with one.
        let outside = TempDir::new().unwrap();
        let secret = outside.path().join("secret.json");
        fs::write(&secret, r#"{"enum": ["LEAKED-FROM-OUTSIDE-FILE"]}"#).unwrap();

        let error = check_with_label_reference(&format!("http://localhost/{}", secret.display())).unwrap_err();

        let message = chain(&error);
        assert!(matches!(error, ValidatorError::CompileValidator { .. }), "{message}");
        assert!(message.contains("names no file inside the schema folders"), "{message}");
        assert!(!message.contains("LEAKED-FROM-OUTSIDE-FILE"), "{message}");
    }

    #[cfg(unix)]
    #[test]
    fn a_custom_schema_referring_to_an_endless_device_does_not_compile() {
        let error = check_with_label_reference("http://localhost//dev/zero").unwrap_err();

        let message = chain(&error);
        assert!(matches!(error, ValidatorError::CompileValidator { .. }), "{message}");
        assert!(message.contains("names no file inside the schema folders"), "{message}");
    }

    #[test]
    fn a_batch_checks_every_entity_in_order() {
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("Sensor.json"), r#"{"type": "object", "required": ["temperature"]}"#).unwrap();
        let validator = validator(directory.path().to_path_buf());
        let entities = vec![entity("Unknown", "urn:ngsi-ld:Unknown:1"), entity("Sensor", "urn:ngsi-ld:Sensor:1")];

        let results = validator.validate_batch(&entities, DiagnosticsLevel::None, RequiredMembers::Decided);

        assert_eq!(results.len(), 2);
        assert!(matches!(&results[0], Ok(outcome) if outcome.verdict() == SchemaVerdict::Absent));
        assert!(matches!(&results[1], Ok(outcome) if outcome.verdict() == SchemaVerdict::Nonconformant));
    }

    #[test]
    fn a_batch_of_one_type_matches_checking_each_entity_on_its_own() {
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("Sensor.json"), r#"{"type": "object", "required": ["id", "type"]}"#).unwrap();
        let validator = validator(directory.path().to_path_buf());
        let entities = vec![
            entity("Sensor", "urn:ngsi-ld:Sensor:1"),
            entity("Sensor", "urn:ngsi-ld:Sensor:2"),
            entity("Sensor", "urn:ngsi-ld:Sensor:3"),
        ];

        let batched = validator.validate_batch(&entities, DiagnosticsLevel::None, RequiredMembers::Decided);

        // Resolving the schema once for the whole batch must not change any entity's verdict.
        for (index, result) in batched.iter().enumerate() {
            let alone = validator.check(&entities[index], DiagnosticsLevel::None, RequiredMembers::Decided).unwrap();
            assert_eq!(result.as_ref().unwrap().verdict(), alone.verdict());
            assert_eq!(result.as_ref().unwrap().verdict(), SchemaVerdict::Conformant);
        }
    }

    #[test]
    fn a_batch_of_a_type_with_no_schema_is_absent_for_every_entity() {
        let directory = TempDir::new().unwrap();
        let validator = validator(directory.path().to_path_buf());
        let entities = vec![entity("Unknown", "urn:ngsi-ld:Unknown:1"), entity("Unknown", "urn:ngsi-ld:Unknown:2")];

        let results = validator.validate_batch(&entities, DiagnosticsLevel::None, RequiredMembers::Decided);

        assert!(
            results
                .iter()
                .all(|result| matches!(result, Ok(outcome) if outcome.verdict() == SchemaVerdict::Absent))
        );
    }

    #[test]
    fn a_batch_mixing_a_schema_backed_type_with_an_unknown_one_verdicts_each_by_its_own_type() {
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("Sensor.json"), r#"{"type": "object", "required": ["id", "type"]}"#).unwrap();
        let validator = validator(directory.path().to_path_buf());
        let entities = vec![entity("Sensor", "urn:ngsi-ld:Sensor:1"), entity("Unknown", "urn:ngsi-ld:Unknown:1")];

        let results = validator.validate_batch(&entities, DiagnosticsLevel::None, RequiredMembers::Decided);

        assert_eq!(results.len(), 2);
        assert!(matches!(&results[0], Ok(outcome) if outcome.verdict() == SchemaVerdict::Conformant));
        assert!(matches!(&results[1], Ok(outcome) if outcome.verdict() == SchemaVerdict::Absent));
    }

    #[test]
    fn a_batch_of_a_type_whose_custom_schema_is_missing_errors_for_every_entity_of_that_type() {
        // The type resolves to an error, so it is absent from the batch's schema table and each of its
        // entities must still report the failure through the per-entity path.
        let directory = TempDir::new().unwrap();
        let custom = HashMap::from([(EntityTypes::from(NameBuf::new("Sensor").unwrap()), directory.path().join("absent.schema.json"))]);
        let validator = validator_with_custom_schemas(directory.path().to_path_buf(), custom);
        let entities = vec![entity("Sensor", "urn:ngsi-ld:Sensor:1"), entity("Sensor", "urn:ngsi-ld:Sensor:2")];

        let results = validator.validate_batch(&entities, DiagnosticsLevel::None, RequiredMembers::Decided);

        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|result| matches!(result, Err(ValidatorError::CustomSchemaMissing { .. }))));
    }

    #[test]
    fn a_nonconformant_entity_in_a_batch_still_carries_its_diagnostics() {
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("Sensor.json"), r#"{"type": "object", "required": ["temperature"]}"#).unwrap();
        let validator = validator(directory.path().to_path_buf());
        let entities = vec![entity("Sensor", "urn:ngsi-ld:Sensor:1")];

        let mut results = validator.validate_batch(&entities, DiagnosticsLevel::Errors, RequiredMembers::Decided);

        let outcome = results.remove(0).unwrap();
        assert_eq!(outcome.verdict(), SchemaVerdict::Nonconformant);
        assert!(matches!(diagnostics(outcome), ValidationDiagnostics::Errors { .. }));
    }

    #[test]
    fn an_entity_whose_required_members_are_decided_on_it_violates_its_schema_by_lacking_one() {
        let directory = TempDir::new().unwrap();
        let validator = requiring_validator(&directory);

        let mut outcome = validator
            .check(&sensor_reading(json!(18.2)), DiagnosticsLevel::Errors, RequiredMembers::Decided)
            .unwrap();

        assert_eq!(outcome.verdict(), SchemaVerdict::Nonconformant);
        assert_eq!(carried(&mut outcome), Vec::<String>::new());
    }

    #[test]
    fn an_entity_lacking_only_required_members_that_are_carried_conforms_and_carries_them() {
        let directory = TempDir::new().unwrap();
        let validator = requiring_validator(&directory);

        for level in [DiagnosticsLevel::None, DiagnosticsLevel::Errors, DiagnosticsLevel::Report] {
            let mut outcome = validator.check(&sensor_reading(json!(18.2)), level, RequiredMembers::Carried).unwrap();

            assert_eq!(outcome.verdict(), SchemaVerdict::Conformant, "{level:?}");
            assert_eq!(carried(&mut outcome), ["dateObserved", "location"], "{level:?}");
        }
    }

    #[test]
    fn a_value_of_the_wrong_type_is_still_decided_on_an_entity_whose_required_members_are_carried() {
        let directory = TempDir::new().unwrap();
        let validator = requiring_validator(&directory);

        let mut outcome = validator
            .check(&sensor_reading(json!("high")), DiagnosticsLevel::Report, RequiredMembers::Carried)
            .unwrap();

        assert_eq!(outcome.verdict(), SchemaVerdict::Nonconformant);
        assert_eq!(carried(&mut outcome), ["dateObserved", "location"]);
        let ValidationDiagnostics::Report { error, entry } = diagnostics(outcome) else {
            panic!("expected report diagnostics");
        };
        assert_eq!(
            error.to_string(),
            format!(
                r#"Entity urn:ngsi-ld:Sensor:1 of type 'Sensor' does not conform to the schema at '{}': 1 violation(s), first at '/pm10': "high" is not of type "number""#,
                directory.path().join("Sensor.json").display()
            )
        );
        let units_with_errors: Vec<&str> = entry.evaluation["details"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|unit| unit.get("errors").is_some())
            .map(|unit| unit["evaluationPath"].as_str().unwrap())
            .collect();
        assert_eq!(units_with_errors, ["/properties/pm10/type"]);
    }

    #[test]
    fn a_batch_carries_the_required_members_of_each_entity() {
        let directory = TempDir::new().unwrap();
        let validator = requiring_validator(&directory);
        let entities = vec![sensor_reading(json!(18.2)), sensor_reading(json!("high"))];

        let mut results = validator.validate_batch(&entities, DiagnosticsLevel::None, RequiredMembers::Carried);

        let mut second = results.remove(1).unwrap();
        let mut first = results.remove(0).unwrap();
        assert_eq!(first.verdict(), SchemaVerdict::Conformant);
        assert_eq!(second.verdict(), SchemaVerdict::Nonconformant);
        assert_eq!(carried(&mut first), ["dateObserved", "location"]);
        assert_eq!(carried(&mut second), ["dateObserved", "location"]);
    }
}
