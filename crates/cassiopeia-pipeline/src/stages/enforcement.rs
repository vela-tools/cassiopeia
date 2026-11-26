use crate::{
    error::PipelineError,
    stages::{
        nonconformant_types::{NonconformantTypes, WarnedEntity},
        pump::BatchSender,
        stage_env::StageEnv,
        validation_abort::abort_error,
        validation_decision::{Decision, Reporting, decide, decide_verdict, diagnostics_level},
        validation_report::SharedReport,
    },
};
use cassiopeia_common::{batch::Batch, signal::Signal, telemetry::run::RunTelemetry};
use cassiopeia_manifest::output::validation_mode::ValidationMode;
use cassiopeia_ngsi_ld::entity::NgsiLdEntity;
use cassiopeia_reporter::{guard::StageGuard, reporter::Reporter};
use cassiopeia_validator::{
    error::Result as ValidatorResult,
    schema_verdict::{DiagnosticsLevel, ValidationDiagnostics, ValidationOutcome},
};
use std::{mem, ops::ControlFlow, sync::Arc};

/// How a stage that renders verdicts enforces them: how strictly, and the report its failures are
/// recorded in.
pub(crate) struct ValidationSettings {
    /// How strictly a verdict is enforced before an entity is written.
    pub(crate) mode: ValidationMode,
    /// The report failures are recorded in, when the run asked for one.
    pub(crate) report: Option<SharedReport>,
}

/// What enforcing one verdict decided for its entity.
enum Enforced {
    /// Forward the entity and count it as processed.
    Passed,
    /// Forward the entity but count it only as a warning, not as processed. The warning counts in
    /// the run's totals only when it is the first of its entity.
    Warned(WarnedEntity),
    /// Tear the run down with this error; the entity is not forwarded.
    Aborted(PipelineError),
}

/// Applies the run's [`ValidationMode`] to the verdicts a stage renders: in the relaxed mode a
/// failure only warns and the entity is still written; in the fail-fast modes a schema-backed failure
/// (and, under the strict mode, a missing schema) emits an error signal that tears the pipeline down.
/// Failures are optionally recorded in the run's report.
///
/// Warnings are grouped by (reason, entity type, schema) across the stage's whole stream and reported
/// once at the end, so a stream in which every entity is nonconformant costs one line per type and
/// schema rather than one per entity.
pub(crate) struct Enforcement {
    /// How strictly a verdict is enforced.
    mode: ValidationMode,
    /// How much work a nonconformant result needs for this run's policy and output.
    diagnostics_level: DiagnosticsLevel,
    /// The report failures are recorded in, present only when the run asked for one.
    report: Option<SharedReport>,
    /// The entity types warned about, grouped by why and by schema, flushed when the stream ends.
    warned_types: NonconformantTypes,
    /// The reporter warnings and the final report-write outcome are logged to.
    reporter: &'static dyn Reporter,
    /// The run telemetry an aborting or warning verdict is counted into, so the run summary's error
    /// and warning totals match the exit status.
    telemetry: Arc<RunTelemetry>,
}

impl Enforcement {
    /// Enforces verdicts as `settings` says, reporting through `env`.
    pub(crate) fn new(settings: ValidationSettings, env: &StageEnv) -> Enforcement {
        let ValidationSettings { mode, report } = settings;
        let reporting = if report.is_some() { Reporting::Enabled } else { Reporting::Disabled };
        Enforcement {
            mode,
            diagnostics_level: diagnostics_level(mode, reporting),
            report,
            warned_types: NonconformantTypes::new(),
            reporter: env.reporter,
            telemetry: Arc::clone(&env.telemetry),
        }
    }

    /// The cheapest diagnostics a verdict needs for this run's policy and report.
    pub(crate) const fn diagnostics_level(&self) -> DiagnosticsLevel {
        self.diagnostics_level
    }

    /// Counts `count` entities as checked, in the report.
    pub(crate) fn observe(&self, count: u64) {
        if let Some(report) = &self.report {
            report.observe(count);
        }
    }

    /// Chooses what happens to `entity` from its verdict, and records what the run reports about it.
    fn enforce(&mut self, entity: &NgsiLdEntity, verdict: ValidatorResult<ValidationOutcome>) -> Enforced {
        match decide(self.mode, &verdict) {
            Decision::Forward => Enforced::Passed,
            Decision::Warn(reason) => Enforced::Warned(match verdict {
                Err(_) => self.warned_types.record([(reason, None)], entity),
                Ok(outcome) => self.warn(entity, outcome),
            }),
            Decision::Abort => abort_error(verdict, entity, self.report.as_ref()).map_or(Enforced::Passed, Enforced::Aborted),
        }
    }

    /// Records the warnings of an entity forwarded despite its checks: one under each schema whose own
    /// check warns, so each schema's failure stands on its own, and every report entry.
    fn warn(&mut self, entity: &NgsiLdEntity, outcome: ValidationOutcome) -> WarnedEntity {
        let mode = self.mode;
        let warned = self.warned_types.record(
            outcome.checks().iter().filter_map(|check| match decide_verdict(mode, check.verdict()) {
                Decision::Warn(reason) => Some((reason, Some(check.schema()))),
                Decision::Forward | Decision::Abort => None,
            }),
            entity,
        );
        if let Some(report) = &self.report {
            report.record(outcome.into_checks().filter_map(|check| match check.into_diagnostics() {
                ValidationDiagnostics::Report { entry, .. } => Some(entry),
                ValidationDiagnostics::None | ValidationDiagnostics::Errors { .. } => None,
            }));
        }
        warned
    }

    /// Reports the warned types and releases the stage's hold on the report, once its stream ended.
    pub(crate) fn finish(&mut self) {
        let warned = mem::replace(&mut self.warned_types, NonconformantTypes::new());
        if !warned.is_empty() {
            warned.report(self.reporter);
        }
        if let Some(report) = self.report.take() {
            report.release(self.reporter);
        }
    }
}

/// One batch's entities as their verdicts are enforced: what is forwarded, how it is counted, and
/// the error that stopped the batch, if one did.
///
/// The counts are distinct on purpose: a passing entity advances the progress bar, a warned one
/// is completed without advancing it (its warning already showed there), and both are forwarded. A
/// series run checks each record of an entity on its own, so only the first warned record of an
/// entity adds a warning, and the run's warnings count the entities it writes.
pub(crate) struct EnforcedBatch<T> {
    /// What is forwarded, in arrival order.
    forwarded: Batch<T>,
    /// Entities that conformed and advance the stage's progress.
    passed: u64,
    /// Entities forwarded despite a warning, counted as completed but not as processed.
    warned: u64,
    /// The warned entities not warned about before, each one warning in the run's totals.
    warnings: u64,
    /// The error that stopped the batch.
    abort: Option<PipelineError>,
}

impl<T: Send + 'static> EnforcedBatch<T> {
    /// An empty batch with room for `capacity` items.
    pub(crate) fn with_capacity(capacity: usize) -> EnforcedBatch<T> {
        EnforcedBatch {
            forwarded: Batch::with_capacity(capacity),
            passed: 0,
            warned: 0,
            warnings: 0,
            abort: None,
        }
    }

    /// Enforces `verdict` on `entity`, forwarding what `forward` makes of it unless the verdict
    /// aborts the run, which breaks the batch: the entities admitted before it are still forwarded,
    /// and the rest of the batch is dropped. Fail-fast is at batch granularity.
    pub(crate) fn admit(
        &mut self,
        enforcement: &mut Enforcement,
        entity: NgsiLdEntity,
        verdict: ValidatorResult<ValidationOutcome>,
        forward: impl FnOnce(NgsiLdEntity) -> T,
    ) -> ControlFlow<()> {
        match enforcement.enforce(&entity, verdict) {
            Enforced::Passed => {
                self.passed += 1;
                self.forwarded.push(forward(entity));
                ControlFlow::Continue(())
            }
            Enforced::Warned(warned) => {
                self.warned += 1;
                match warned {
                    WarnedEntity::New => self.warnings += 1,
                    WarnedEntity::Repeated => {}
                }
                self.forwarded.push(forward(entity));
                ControlFlow::Continue(())
            }
            Enforced::Aborted(error) => {
                self.abort = Some(error);
                ControlFlow::Break(())
            }
        }
    }

    /// Records the batch's tally and hands what it forwards downstream, then the error that stopped
    /// it, if one did.
    pub(crate) fn send(self, enforcement: &Enforcement, stage: &StageGuard, tx: &BatchSender<T>) -> ControlFlow<()> {
        let EnforcedBatch {
            forwarded,
            passed,
            warned,
            warnings,
            abort,
        } = self;
        if warnings > 0 {
            stage.warn_inc_by(warnings);
            enforcement.telemetry.add_warnings(warnings);
        }
        let sent = if forwarded.is_empty() {
            ControlFlow::Continue(())
        } else if stage.measure_output_wait(|| tx.send(Signal::Data(forwarded)).is_ok()) {
            stage.inc_by(passed);
            // A warned entity is still forwarded, so it completes the stage's work, but it is not
            // counted as processed on the bar (`warn_inc_by` already reflected it there).
            stage.complete(warned);
            ControlFlow::Continue(())
        } else {
            stage.fail(passed.saturating_add(warned));
            ControlFlow::Break(())
        };

        match abort {
            Some(error) => {
                stage.fail(1);
                enforcement.telemetry.add_errors(1);
                let _ = tx.send(Signal::Error(error));
                ControlFlow::Break(())
            }
            None => sent,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        controller::RunController,
        stages::{
            enforcement::{Enforced, Enforcement, ValidationSettings},
            stage_env::StageEnv,
        },
        test_reporter::RecordingReporter,
    };
    use cassiopeia_common::{channel::ChannelPolicy, telemetry::run::RunTelemetry};
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, schema_code::SchemaCode},
        context_field::ContextField,
        schema_label::SchemaLabel,
    };
    use cassiopeia_manifest::output::validation_mode::ValidationMode;
    use cassiopeia_ngsi_ld::{
        entity::{NgsiLdEntity, name::NameBuf, ngsi_ld_uri::NgsiLdUri},
        qualified_data_model::QualifiedDataModel,
    };
    use cassiopeia_reporter::reporter::Reporter;
    use cassiopeia_validator::{
        schema_check::SchemaCheck,
        schema_location::SchemaLocation,
        schema_verdict::{ValidationDiagnostics, ValidationOutcome},
    };
    use pretty_assertions::assert_eq;
    use std::{path::PathBuf, str::FromStr, sync::Arc};

    /// A controller that never cancels.
    struct NeverCancel;

    impl RunController for NeverCancel {
        fn should_cancel(&self) -> bool {
            false
        }
    }

    /// Enforcement under `mode`, reporting to `reporter`, with no report file.
    fn enforcement(mode: ValidationMode, reporter: &'static dyn Reporter) -> Enforcement {
        let env = StageEnv {
            channel_policy: ChannelPolicy::Unbounded,
            reporter,
            controller: Arc::new(NeverCancel),
            telemetry: Arc::new(RunTelemetry::new()),
        };
        Enforcement::new(ValidationSettings { mode, report: None }, &env)
    }

    /// The schema of the Smart Data Model `model`.
    fn of_model(model: &str) -> Arc<SchemaLocation> {
        let model = QualifiedDataModel::from_str(model).unwrap();
        let path = PathBuf::from(format!("/schemas/{model}.json"));
        Arc::new(SchemaLocation::Model { model, path })
    }

    fn building() -> NgsiLdEntity {
        NgsiLdEntity::new("urn:ngsi-ld:Building:1".parse::<NgsiLdUri>().unwrap(), NameBuf::new("Building").unwrap().into())
    }

    /// The outcome of an entity whose first schema does not exist and which fails its second.
    fn absent_beside_nonconformant() -> ValidationOutcome {
        ValidationOutcome::new([
            SchemaCheck::absent(of_model("dataModel.Nope/Building")),
            SchemaCheck::nonconformant(of_model("dataModel.Building/Building"), ValidationDiagnostics::None),
        ])
    }

    #[test]
    fn a_relaxed_run_warns_only_about_the_schema_the_entity_fails_beside_one_that_does_not_exist() {
        static REPORTER: RecordingReporter = RecordingReporter::new();
        let mut enforcement = enforcement(ValidationMode::Warn, &REPORTER);

        let enforced = enforcement.enforce(&building(), Ok(absent_beside_nonconformant()));
        enforcement.finish();

        assert!(matches!(enforced, Enforced::Warned(_)));
        let diagnostics = REPORTER.diagnostics();
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, DiagnosticCode::Schema(SchemaCode::Nonconformant));
        assert!(
            diagnostics[0]
                .defining
                .contains(&ContextField::Schema(SchemaLabel::new("dataModel.Building/Building")))
        );
    }

    #[test]
    fn a_run_failing_when_a_schema_exists_aborts_on_an_entity_failing_one_beside_one_that_does_not_exist() {
        static REPORTER: RecordingReporter = RecordingReporter::new();
        let mut enforcement = enforcement(ValidationMode::FailWhenSchema, &REPORTER);

        assert!(matches!(
            enforcement.enforce(&building(), Ok(absent_beside_nonconformant())),
            Enforced::Aborted(_)
        ));
    }
}
