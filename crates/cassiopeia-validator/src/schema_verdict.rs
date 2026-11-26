use crate::{carried_members::CarriedMembers, error::ValidatorError, report::ValidationReportEntry, schema_check::SchemaCheck};
use smallvec::SmallVec;
use std::mem;

/// How much information a schema check should produce for a nonconformant entity.
///
/// Conformant and absent-schema outcomes never construct diagnostics, regardless of this setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticsLevel {
    /// Return only the three-state verdict.
    None,
    /// Include human-readable validation errors for a pipeline failure.
    Errors,
    /// Include both human-readable errors and JSON Schema list output for a report.
    Report,
}

/// The outcome of checking one entity against one JSON Schema.
///
/// The three states are kept distinct so the pipeline stage can apply a validation policy that
/// treats a made-up data model (no schema) differently from a schema-backed violation. The
/// validator renders the verdict; it never decides what a verdict means for the run.
///
/// The verdicts are ordered by what each can cost the run, from nothing to an abort in every
/// enforcing mode, so the verdict of an entity checked against several schemas is the greatest of
/// theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SchemaVerdict {
    /// A schema exists and the entity conforms to every rule decided on it.
    ///
    /// A member the schema requires at the top level is not decided on an entity checked with
    /// [`RequiredMembers::Carried`](crate::required_members::RequiredMembers::Carried): one the
    /// entity lacks is carried with its outcome instead.
    Conformant,

    /// No schema file exists; nothing was checked.
    Absent,

    /// A schema exists and the entity violates it.
    Nonconformant,
}

/// Diagnostics attached to a nonconformant verdict when the caller requested them.
#[derive(Debug)]
pub enum ValidationDiagnostics {
    /// The caller requested only a verdict, so no additional validation pass was performed.
    None,
    /// Human-readable errors were requested for a pipeline failure.
    Errors {
        /// The typed validation failure.
        error: Box<ValidatorError>,
    },
    /// Human-readable errors and structured JSON Schema list output were requested.
    Report {
        /// The typed validation failure.
        error: Box<ValidatorError>,
        /// The report entry in JSON Schema list output format.
        entry: ValidationReportEntry,
    },
}

/// The checks of one entity against each of its schemas, in the order the schemas take precedence,
/// with the members those schemas require at the top level that it lacks, when those are carried
/// rather than decided on it.
///
/// An entity is checked against a schema per data model it follows, so each schema's failure stands
/// on its own: a report entry, an abort and a warning each name the schema they are about.
#[derive(Debug)]
pub struct ValidationOutcome {
    /// One check per schema; most entities have one.
    checks: SmallVec<[SchemaCheck; 1]>,
    /// The members the schemas require at the top level that the entity lacks.
    carried: CarriedMembers,
}

impl ValidationOutcome {
    /// The outcome made of `checks`, carrying no member.
    #[must_use]
    pub fn new(checks: impl IntoIterator<Item = SchemaCheck>) -> ValidationOutcome {
        ValidationOutcome {
            checks: checks.into_iter().collect(),
            carried: CarriedMembers::none(),
        }
    }

    /// The greatest verdict of the checks, or [`SchemaVerdict::Conformant`] when there are none: an
    /// entity no schema finds fault with conforms.
    #[must_use]
    pub fn verdict(&self) -> SchemaVerdict {
        self.checks.iter().map(SchemaCheck::verdict).max().unwrap_or(SchemaVerdict::Conformant)
    }

    /// The checks, in the order the schemas take precedence.
    #[must_use]
    pub fn checks(&self) -> &[SchemaCheck] {
        &self.checks
    }

    /// Consumes the outcome and returns its checks, in the order the schemas take precedence.
    pub fn into_checks(self) -> impl Iterator<Item = SchemaCheck> {
        self.checks.into_iter()
    }

    /// The same outcome, carrying the members the checked entity lacks.
    #[must_use]
    pub fn carrying(self, carried: CarriedMembers) -> ValidationOutcome {
        ValidationOutcome { carried, ..self }
    }

    /// Takes the members carried with the outcome, leaving none.
    pub fn take_carried(&mut self) -> CarriedMembers {
        mem::take(&mut self.carried)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        schema_check::SchemaCheck,
        schema_location::SchemaLocation,
        schema_verdict::{SchemaVerdict, ValidationDiagnostics, ValidationOutcome},
    };
    use pretty_assertions::assert_eq;
    use std::{path::PathBuf, sync::Arc};

    fn schema(file: &str) -> Arc<SchemaLocation> {
        Arc::new(SchemaLocation::Folder(PathBuf::from(file)))
    }

    #[test]
    fn the_verdicts_are_ordered_by_what_they_cost_the_run() {
        assert!(SchemaVerdict::Conformant < SchemaVerdict::Absent);
        assert!(SchemaVerdict::Absent < SchemaVerdict::Nonconformant);
    }

    #[test]
    fn the_verdict_of_several_checks_is_the_greatest_of_theirs() {
        let absent_beside_conformant = ValidationOutcome::new([SchemaCheck::conformant(schema("/a.json")), SchemaCheck::absent(schema("/b.json"))]);
        let nonconformant_beside_absent = ValidationOutcome::new([
            SchemaCheck::absent(schema("/a.json")),
            SchemaCheck::nonconformant(schema("/b.json"), ValidationDiagnostics::None),
        ]);

        assert_eq!(absent_beside_conformant.verdict(), SchemaVerdict::Absent);
        assert_eq!(nonconformant_beside_absent.verdict(), SchemaVerdict::Nonconformant);
    }

    #[test]
    fn an_outcome_without_checks_conforms() {
        assert_eq!(ValidationOutcome::new([]).verdict(), SchemaVerdict::Conformant);
    }
}
