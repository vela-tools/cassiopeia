use crate::{
    carried_members::{CarriedMembers, remove_carried_units},
    error::{Result, ValidatorError},
    report::ValidationReportEntry,
    required_members::RequiredMembers,
    schema_check::SchemaCheck,
    schema_location::SchemaLocation,
    schema_verdict::{DiagnosticsLevel, ValidationDiagnostics},
    schema_violations::SchemaViolations,
};
use cassiopeia_ngsi_ld::entity::NgsiLdEntity;
use jsonschema::Validator as JsonSchemaValidator;
use serde_json::Value;
use std::sync::Arc;

/// One entity, serialized once, checked against each of its schemas in turn, gathering the members
/// they require at the top level that it lacks when those are carried rather than decided on it.
pub(crate) struct EntityCheck<'a> {
    /// The entity itself.
    entity: &'a NgsiLdEntity,
    /// The entity, serialized as it is checked.
    value: &'a Value,
    /// The members the schemas checked so far require that the entity lacks.
    carried: CarriedMembers,
}

impl<'a> EntityCheck<'a> {
    /// A check of `entity`, serialized as `value`, against no schema yet.
    pub(crate) const fn new(entity: &'a NgsiLdEntity, value: &'a Value) -> EntityCheck<'a> {
        EntityCheck {
            entity,
            value,
            carried: CarriedMembers::none(),
        }
    }

    /// Checks the entity against the schema at `schema`, which `validator` compiles, with the
    /// diagnostics `level` asks for, deciding the members the schema requires at the top level where
    /// `required` says.
    ///
    /// An entity whose required members are carried, and that fails the schema, has every violation
    /// read to tell the members it lacks from the rest, whatever diagnostics were asked for: the
    /// verdict depends on whether anything else is broken.
    pub(crate) fn against(
        &mut self,
        schema: &Arc<SchemaLocation>,
        validator: &JsonSchemaValidator,
        level: DiagnosticsLevel,
        required: RequiredMembers,
    ) -> Result<SchemaCheck> {
        if validator.is_valid(self.value) {
            return Ok(SchemaCheck::conformant(Arc::clone(schema)));
        }

        let failure = Failure {
            schema,
            validator,
            entity_value: self.value,
            entity: self.entity,
        };
        let diagnostics = match required {
            RequiredMembers::Decided => failure.diagnostics(level, required, || SchemaViolations::collect(validator, self.value))?,
            RequiredMembers::Carried => {
                let (carried, violations) = CarriedMembers::split(validator, self.value, schema);
                self.carried.absorb(carried);
                if violations.is_empty() {
                    return Ok(SchemaCheck::conformant(Arc::clone(schema)));
                }
                failure.diagnostics(level, required, || violations)?
            }
        };
        Ok(SchemaCheck::nonconformant(Arc::clone(schema), diagnostics))
    }

    /// The members the schemas checked require at the top level that the entity lacks.
    pub(crate) fn into_carried(self) -> CarriedMembers {
        self.carried
    }
}

/// One entity known to fail one of its schemas, and what it failed.
struct Failure<'a> {
    /// Where the schema it failed is found.
    schema: &'a Arc<SchemaLocation>,
    /// The schema it failed.
    validator: &'a JsonSchemaValidator,
    /// The entity, serialized as it was checked.
    entity_value: &'a Value,
    /// The entity itself.
    entity: &'a NgsiLdEntity,
}

impl Failure<'_> {
    /// The diagnostics `level` asks for, naming `violations`, the rules the entity broke that are
    /// decided on it, gathered only when they are asked for.
    fn diagnostics(&self, level: DiagnosticsLevel, required: RequiredMembers, violations: impl FnOnce() -> SchemaViolations) -> Result<ValidationDiagnostics> {
        match level {
            DiagnosticsLevel::None => Ok(ValidationDiagnostics::None),
            DiagnosticsLevel::Errors => Ok(ValidationDiagnostics::Errors {
                error: Box::new(self.validation_error(violations())),
            }),
            DiagnosticsLevel::Report => {
                let error = Box::new(self.validation_error(violations()));
                let entry = ValidationReportEntry {
                    // Report entries outlive the borrowed entity and therefore own their identity.
                    entity_id: self.entity.id.clone(),
                    entity_type: self.entity.entity_type.clone(),
                    schema: Arc::clone(self.schema),
                    evaluation: self.evaluation(required)?,
                };
                Ok(ValidationDiagnostics::Report { error, entry })
            }
        }
    }

    /// The entity's list-format evaluation, without the units of members carried rather than decided.
    fn evaluation(&self, required: RequiredMembers) -> Result<Value> {
        let mut evaluation = serde_json::to_value(self.validator.evaluate(self.entity_value).list()).map_err(|source| ValidatorError::SerializeEvaluation {
            source,
            // The error must own its context after this borrowed entity leaves the check.
            entity_type: self.entity.entity_type.clone(),
        })?;
        match required {
            RequiredMembers::Decided => {}
            RequiredMembers::Carried => remove_carried_units(&mut evaluation),
        }
        Ok(evaluation)
    }

    /// The failure naming `violations`.
    fn validation_error(&self, violations: SchemaViolations) -> ValidatorError {
        ValidatorError::ValidationFailed {
            // Diagnostics must own their identity after the borrowed entity leaves validation.
            entity_id: self.entity.id.clone(),
            entity_type: self.entity.entity_type.clone(),
            schema: Arc::clone(self.schema),
            violations,
        }
    }
}
