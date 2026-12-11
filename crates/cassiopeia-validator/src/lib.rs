//! Validation stage for the Cassiopeia pipeline.
//!
//! Checks NGSI-LD entities against JSON Schema definitions: one schema per Smart Data Model an
//! entity follows, the custom schema its type requested, or the schema named after its type. Schemas
//! are loaded from disk on first use and cached for the lifetime of the validator, and a schema file
//! that does not exist yields [`SchemaVerdict::Absent`](schema_verdict::SchemaVerdict) (validation is
//! opt-in). The [`SchemaValidator`](schema_validator::SchemaValidator) is the standard
//! implementation, backed by the [`jsonschema`] crate.

pub mod carried_members;
mod entity_check;
pub mod error;
pub mod reference_path;
pub mod report;
pub mod required_members;
pub mod retriever;
pub mod schema_check;
pub mod schema_file;
pub mod schema_location;
pub mod schema_validator;
pub mod schema_validator_config;
pub mod schema_verdict;
pub mod schema_violation;
pub mod schema_violation_kind;
pub mod schema_violations;
pub mod validator;

#[cfg(test)]
mod tests {
    use crate::{
        required_members::RequiredMembers,
        schema_validator::SchemaValidator,
        schema_validator_config::SchemaValidatorConfig,
        schema_verdict::{DiagnosticsLevel, SchemaVerdict},
        validator::Validator,
    };
    use cassiopeia_common::representation::NgsiLdRepresentation;
    use cassiopeia_ngsi_ld::entity::{NgsiLdEntity, name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use pretty_assertions::assert_eq;
    use std::collections::HashMap;
    use tempfile::TempDir;

    #[test]
    fn the_public_surface_checks_an_entity_end_to_end() {
        let directory = TempDir::new().unwrap();
        let validator = SchemaValidator::new(SchemaValidatorConfig {
            schemas_folder: directory.path().to_path_buf(),
            custom_schemas: HashMap::new(),
            representation: NgsiLdRepresentation::Normalized,
        });
        let entity = NgsiLdEntity::new("urn:ngsi-ld:Unknown:1".parse::<NgsiLdUri>().unwrap(), NameBuf::new("Unknown").unwrap().into());

        let outcome = validator.check(&entity, DiagnosticsLevel::None, RequiredMembers::Decided).unwrap();
        assert_eq!(outcome.verdict(), SchemaVerdict::Absent);
    }
}
