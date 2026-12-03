use crate::{
    attempt_scratch::AttemptScratch,
    context_resolution::resolve_context_source,
    controller::{AtomicBoolController, RunController},
    cursor_stores::CycleCursors,
    cycle_outcome::CycleOutcome,
    error::{PipelineError, Result},
    first_cycle::CycleOrder,
    format_deprecation_report::report_deprecated_formats,
    input_config::InputConfig,
    mapping_finding_report::report_mapping_findings,
    mapping_loading::{LoadedMapping, load_mapping},
    memory_sampler::MemorySampler,
    observer::{PipelineProgress, PipelineResult},
    phase1::CycleLane,
    pipeline::Pipeline,
    pipeline_stage::PipelineStage,
    scheduled_run::ScheduledRun,
    schema_resolution::resolve_custom_schemas,
    stages::collector::lane_collector,
};
use cassiopeia_collector::{downloader::Downloader, sensorthings::unread_check::UnreadCheck};
use cassiopeia_common::{telemetry::run::RunTelemetry, user_agent::UserAgent};
use cassiopeia_expander::router::{CollectionRoutes, MappingRouter};
use cassiopeia_manifest::mapping_binding::MappingBinding;
use cassiopeia_mapping::{
    compiled::compiled_mapping::CompiledMapping,
    mapping_file::MappingFile,
    template::runner::TemplateRunner,
    value_type_agreement::check_value_types,
};
use cassiopeia_ngsi_ld::entity::context::ContextSource;
use cassiopeia_value_type_expansion::value_type_expander::ValueTypeExpander;
use indexmap::IndexMap;
use std::{path::Path, sync::Arc};

impl Pipeline {
    /// Resolves every input into the store, then extracts, transforms, validates, and writes the
    /// resulting entities.
    ///
    /// # Errors
    ///
    /// Returns [`PipelineError`](crate::error::PipelineError) when a mapping fails to load, the
    /// resolver reports a failure, a validation abort or writer failure tears the output phase down,
    /// or a cursor's positions cannot be read before the cycle or committed after it.
    ///
    /// A cycle that did not fail is [`CycleOutcome::Stopped`] once the run is being stopped, and
    /// [`CycleOutcome::Completed`] otherwise. The cursors of incremental inputs advance only in a
    /// completed cycle; otherwise the next cycle reads from where this one did.
    pub(crate) fn run_cycle(&self, run: &ScheduledRun) -> Result<CycleOutcome> {
        let mut runner = TemplateRunner::new();

        // Compile every input's mappings into the shared runner, deduplicating by file so a mapping
        // referenced by two collections (or two inputs), under any path naming its file, compiles once
        // and is shared behind one `Arc`. Each input's binding becomes a router the expander selects
        // mappings from. The mappings keep the order they were first loaded in, which is the order
        // their warnings are reported in, each naming its file by the path it was first loaded from.
        let mut compiled: IndexMap<MappingFile, LoadedMapping> = IndexMap::new();
        let mut loaded: Vec<(&InputConfig, MappingRouter)> = Vec::with_capacity(self.inputs.len());
        for input in &self.inputs {
            let router = build_router(&input.mapping_binding, &mut compiled, &mut runner)?;
            loaded.push((input, router));
        }

        // Snapshot the resolver only once every mapping's templates are registered, then share it
        // across the expanders, the fragment resolver, and the extractor.
        let template_resolver = runner.resolver();

        let context = resolve_context_source(&loaded, &self.output.global_context_mode, &self.config.schemas_folder, self.context.reporter)?;
        check_declared_value_types(
            compiled.values().map(|loaded| (loaded.path.as_path(), loaded.mapping.as_ref())),
            &context,
            &self.config.default_user_agent,
        )?;

        let fragment_resolver = self.create_resolver(template_resolver.clone())?;
        let writer = self.create_writer(context)?;

        // Custom schemas are resolved once here: a remote source is downloaded to a temp file whose
        // directory `resolved_schemas` owns. That binding is held until after `run_phase2` returns so
        // the temp files outlive the validator's lazy, first-use schema compilation.
        let resolved_schemas = resolve_custom_schemas(
            &loaded,
            self.output.global_validation_schema.as_ref(),
            self.context.reporter,
            &self.config.default_user_agent,
            self.context.shutdown,
        )?;
        let validator = self.create_validator(resolved_schemas.by_type);

        // One cancellation source per cycle is shared by all pipeline stages; it reads the
        // process-lifetime shutdown flag set by the signal handler.
        let controller: Arc<dyn RunController> = Arc::new(AtomicBoolController::new(self.context.shutdown));
        let telemetry = Arc::new(RunTelemetry::new());
        // Sample process resident memory for the whole run; dropped just before the final snapshot so
        // the peak and average are complete when the summary reads them.
        let memory_sampler = MemorySampler::start(Arc::clone(&telemetry));

        // Every collector of the attempt downloads into this one folder, so a retried attempt starts
        // from an empty one, and dropping it removes every download however the attempt ends.
        let scratch = AttemptScratch::create(&self.config.temporary_folder, self.context.reporter)?;
        let mut cursors = self.cursors.start_cycle()?;
        // The format a mapping is written in, and a key it declares without effect, stay so for the
        // whole run, so only the run's first cycle names them, before any record is read; the same
        // cycle makes the run's one check for unread `MultiDatastreams`.
        let unread_check = match self.first_cycle.claim() {
            CycleOrder::First => {
                let formats = compiled.values().map(|loaded| (loaded.path.as_path(), loaded.format));
                telemetry.add_warnings(report_deprecated_formats(self.context.reporter, formats));
                let findings = compiled.values().map(|loaded| (loaded.path.as_path(), loaded.findings.as_slice()));
                telemetry.add_warnings(report_mapping_findings(self.context.reporter, findings));
                UnreadCheck::Due
            }
            CycleOrder::Later => UnreadCheck::Done,
        };
        let lanes = loaded
            .into_iter()
            .zip(0_u32..)
            .map(|((input, router), number)| CycleLane {
                input,
                router,
                collector: lane_collector(
                    &input.source,
                    &mut cursors,
                    unread_check,
                    input.format_override,
                    run.start,
                    Downloader::new(
                        self.config.default_user_agent.clone(),
                        // The lane configuration is borrowed and reused every cycle, so the downloader owns a copy.
                        input.headers.clone(),
                        self.context.shutdown,
                    ),
                    self.context.shutdown,
                ),
                scratch: scratch.files_of(number),
            })
            .collect();
        let resolved_count = self.run_phase1(lanes, &template_resolver, &fragment_resolver, run, &controller, Arc::clone(&telemetry))?;
        telemetry.set_unique_entities(resolved_count);
        self.context.observer.on_progress(&PipelineProgress {
            stage: PipelineStage::ResolverSink,
            processed: resolved_count,
            total: None,
            telemetry: Some(telemetry.snapshot()),
        });

        let phase2_result = self.run_phase2(
            fragment_resolver,
            template_resolver,
            resolved_count,
            validator,
            writer,
            Arc::clone(&controller),
            Arc::clone(&telemetry),
        );
        let cycle_result = phase2_result.and_then(|()| self.close_cycle(cursors, controller.as_ref()));
        drop(memory_sampler);
        let telemetry_snapshot = telemetry.snapshot();
        // The attempt's scratch folder goes once its tallies are taken and before it reports how it
        // ended. A stop can leave a stage still running, and one that then fails to read a download
        // removed under it counts against nothing the cycle reports.
        drop(scratch);
        // The reasons a run's failures grouped under are the reporter's own tally; the pipeline
        // hands it none, and the deduplicating middleware appends what it collected.
        self.context.reporter.summary(&telemetry_snapshot, &[]);
        self.context.observer.on_progress(&PipelineProgress {
            stage: PipelineStage::Writer,
            processed: telemetry_snapshot.counters.entities_written,
            total: Some(telemetry_snapshot.counters.unique_entities),
            telemetry: Some(telemetry_snapshot.clone()),
        });
        self.context.observer.on_complete(&PipelineResult {
            input_records: telemetry_snapshot.counters.input_records,
            output_entities: telemetry_snapshot.counters.entities_written,
            // A fatal phase-2 abort emits no per-entity counter, so the completion result reflects it
            // even when the stage counted no failing entity.
            errors: telemetry_snapshot.counters.errors.max(u64::from(cycle_result.is_err())),
            warnings: telemetry_snapshot.counters.warnings,
            telemetry: telemetry_snapshot,
        });

        // The summary above is reported first, then the typed error propagates so the run's exit
        // status records the failure.
        cycle_result
    }

    /// Ends a cycle that succeeded: stopped, when the run is being stopped, or completed, once its
    /// cursor updates are committed.
    ///
    /// A stop may have cut any stage short, so a stopped cycle commits nothing and the next cycle
    /// reads what it read again. The stop is read once, here, so the outcome a cycle reports and
    /// whether its cursors moved always agree.
    fn close_cycle(&self, cursors: CycleCursors, controller: &dyn RunController) -> Result<CycleOutcome> {
        if controller.should_cancel() {
            return Ok(CycleOutcome::Stopped);
        }
        self.cursors.commit(cursors)?;
        Ok(CycleOutcome::Completed)
    }
}

/// Builds the mapping router for one input's binding, compiling each distinct path once.
fn build_router(binding: &MappingBinding, compiled: &mut IndexMap<MappingFile, LoadedMapping>, runner: &mut TemplateRunner) -> Result<MappingRouter> {
    match binding {
        MappingBinding::Single { mapping } => Ok(MappingRouter::Single(compile_mapping(compiled, runner, mapping)?)),
        MappingBinding::Collections { mappings } => {
            let mut routes = CollectionRoutes::default();
            routes.reserve(mappings.len());
            for entry in mappings {
                let mapping = compile_mapping(compiled, runner, entry.mapping())?;
                routes.insert(entry.collection().clone(), mapping);
            }
            Ok(MappingRouter::Collections(routes))
        }
    }
}

/// Loads and compiles the mapping at `path`, reusing an already-compiled one for the same file.
fn compile_mapping(compiled: &mut IndexMap<MappingFile, LoadedMapping>, runner: &mut TemplateRunner, path: &Path) -> Result<Arc<CompiledMapping>> {
    let file = MappingFile::of(path)?;
    if let Some(existing) = compiled.get(&file) {
        return Ok(Arc::clone(&existing.mapping));
    }

    let loaded = load_mapping(path, runner)?;
    let mapping = Arc::clone(&loaded.mapping);
    compiled.insert(file, loaded);
    Ok(mapping)
}

/// Refuses the run when a mapping, read from the document beside it, declares a `valueType` that
/// disagrees with its attribute once expanded against the `@context` its entities are written with.
///
/// Expansion needs that `@context`, which only the run knows, so this runs once it is resolved and
/// before a record is read. A `@context` that cannot be loaded refuses the run as well: a `valueType`
/// that cannot be expanded cannot be checked.
fn check_declared_value_types<'a>(
    mappings: impl IntoIterator<Item = (&'a Path, &'a CompiledMapping)>,
    context: &ContextSource,
    user_agent: &UserAgent,
) -> Result<()> {
    let expander = ValueTypeExpander::new(user_agent).map_err(PipelineError::ValueTypeExpander)?;

    mappings
        .into_iter()
        .try_for_each(|(document, mapping)| check_value_types(mapping, document, &expander, context))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{
        cycle::{build_router, check_declared_value_types},
        error::PipelineError,
    };
    use cassiopeia_common::{collection::CollectionName, error::io::IoError, user_agent::UserAgent};
    use cassiopeia_diagnostic::{
        cause::Cause,
        code::{diagnostic_code::DiagnosticCode, run_code::RunCode},
        diagnostic_builder::from_error,
        severity::Severity,
    };
    use cassiopeia_expander::router::MappingRouter;
    use cassiopeia_manifest::mapping_binding::{CollectionMapping, MappingBinding};
    use cassiopeia_mapping::{compiled::compiled_mapping::CompiledMapping, error::MappingError, template::runner::TemplateRunner, template_site::TemplateSite};
    use cassiopeia_mapping_v4::read::compile;
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, context::ContextSource, name::NameBuf};
    use indexmap::IndexMap;
    use pretty_assertions::assert_eq;
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::Arc,
    };
    use temp_dir::TempDir;

    fn write_mapping(dir: &TempDir, name: &str, data_model: &str) -> PathBuf {
        let path = dir.path().join(name);
        let document = format!(
            r#"{{ version: "v4", dataModel: "{data_model}", identity: {{ entityName: "E-{{{{ id }}}}" }}, attributes: {{ v: {{ source: "{{{{ v }}}}" }} }} }}"#
        );
        fs::write(&path, document).unwrap();
        path
    }

    fn loaded_mapping(attributes: &str) -> CompiledMapping {
        let document = format!(r#"{{ version: "v4", dataModel: "Alert", identity: {{ entityName: "A-{{{{ id }}}}" }}, attributes: {attributes} }}"#);
        compile(&document, Path::new("alert.json5"), &mut TemplateRunner::new()).unwrap().0
    }

    #[test]
    fn mappings_whose_value_types_agree_with_their_attributes_let_the_run_start() {
        let mapping = loaded_mapping(r#"{ due: { source: "{{ due }}", transformation: "datetime", valueType: "DateTime" } }"#);

        assert!(
            check_declared_value_types(
                [(Path::new("alert.json5"), &mapping)],
                &ContextSource::None,
                &UserAgent::from("test".to_owned())
            )
            .is_ok()
        );
    }

    #[test]
    fn a_value_type_contradicting_its_transformation_refuses_the_run_as_an_unusable_mapping() {
        let agreeing = loaded_mapping(r#"{ due: { source: "{{ due }}", transformation: "date", valueType: "Date" } }"#);
        let contradicting = loaded_mapping(r#"{ due: { source: "{{ due }}", transformation: "date", valueType: "Time" } }"#);

        let error = check_declared_value_types(
            [(Path::new("agreeing.json5"), &agreeing), (Path::new("alert.json5"), &contradicting)],
            &ContextSource::None,
            &UserAgent::from("test".to_owned()),
        )
        .expect_err("the second mapping contradicts its transformation");

        assert!(matches!(error, PipelineError::Mapping(MappingError::ValueTypeContradictsTransformation { .. })));
        assert_eq!(
            error.to_string(),
            "Attribute `due` in the mapping document at 'alert.json5' declares `valueType: \"Time\"`, but `transformation: \"date\"` produces a `Date`; declare `Date` or remove the `valueType`"
        );
        assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Run(RunCode::MappingUnusable));
    }

    #[test]
    fn a_single_binding_builds_a_single_router() {
        let dir = TempDir::new().unwrap();
        let path = write_mapping(&dir, "camera.json5", "Camera");
        let binding = MappingBinding::Single { mapping: path };

        let mut compiled = IndexMap::new();
        let mut runner = TemplateRunner::new();
        let router = build_router(&binding, &mut compiled, &mut runner).unwrap();

        assert!(matches!(router, MappingRouter::Single(_)));
        assert_eq!(compiled.len(), 1);
    }

    #[test]
    fn collections_pointing_at_one_path_compile_once_and_share_an_arc() {
        let dir = TempDir::new().unwrap();
        let camera = write_mapping(&dir, "camera.json5", "Camera");
        let sensor = write_mapping(&dir, "sensor.json5", "Sensor");
        let binding = MappingBinding::Collections {
            mappings: vec![
                CollectionMapping::new(CollectionName::from("Camera"), camera.clone()),
                CollectionMapping::new(CollectionName::from("Camera Area"), camera),
                CollectionMapping::new(CollectionName::from("Flowcount"), sensor),
            ],
        };

        let mut compiled = IndexMap::new();
        let mut runner = TemplateRunner::new();
        let router = build_router(&binding, &mut compiled, &mut runner).unwrap();

        let MappingRouter::Collections(by_label) = router else {
            panic!("a mappings binding must build a collections router");
        };
        // Two distinct paths compiled despite three collections; the shared path is compiled once.
        assert_eq!(compiled.len(), 2);
        assert_eq!(by_label.len(), 3);
        let camera = &by_label[&CollectionName::from("Camera")];
        let camera_area = &by_label[&CollectionName::from("Camera Area")];
        assert!(Arc::ptr_eq(camera, camera_area));
        assert!(!Arc::ptr_eq(camera, &by_label[&CollectionName::from("Flowcount")]));
    }

    #[test]
    fn collections_naming_one_file_by_two_paths_compile_it_once_under_the_first_path() {
        let dir = TempDir::new().unwrap();
        let camera = write_mapping(&dir, "camera.json5", "Camera");
        let binding = MappingBinding::Collections {
            mappings: vec![
                CollectionMapping::new(CollectionName::from("Camera"), camera.clone()),
                CollectionMapping::new(CollectionName::from("Camera Area"), dir.path().join(".").join("camera.json5")),
            ],
        };

        let mut compiled = IndexMap::new();
        let router = build_router(&binding, &mut compiled, &mut TemplateRunner::new()).unwrap();

        let MappingRouter::Collections(by_label) = router else {
            panic!("a mappings binding must build a collections router");
        };
        assert_eq!(compiled.len(), 1);
        assert_eq!(compiled.values().map(|loaded| &loaded.path).collect::<Vec<&PathBuf>>(), [&camera]);
        assert!(Arc::ptr_eq(
            &by_label[&CollectionName::from("Camera")],
            &by_label[&CollectionName::from("Camera Area")]
        ));
    }

    #[test]
    fn a_mapping_path_naming_no_file_fails_to_load_naming_the_path() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("absent.json5");
        let binding = MappingBinding::Single { mapping: path.clone() };

        let mut compiled = IndexMap::new();
        let Err(error) = build_router(&binding, &mut compiled, &mut TemplateRunner::new()) else {
            panic!("a path naming no file must not build a router");
        };

        assert!(
            matches!(&error, PipelineError::Mapping(MappingError::Io(IoError::FileOperation { path: failed, .. })) if *failed == path),
            "{error:?}"
        );
        assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Run(RunCode::MappingUnusable));
        assert!(compiled.is_empty());
    }

    #[test]
    fn a_mapping_with_an_uncompilable_template_fails_to_load_as_an_unusable_mapping() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("sensor.json5");
        fs::write(
            &path,
            r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { temperature: { source: "{{ t | upper " } } }"#,
        )
        .unwrap();
        let binding = MappingBinding::Single { mapping: path.clone() };

        let mut compiled = IndexMap::new();
        let Err(error) = build_router(&binding, &mut compiled, &mut TemplateRunner::new()) else {
            panic!("a mapping with an uncompilable template must not build a router");
        };

        assert!(matches!(
            &error,
            PipelineError::Mapping(MappingError::UncompilableTemplate { location, .. })
                if *location.root.document == *path && location.site == TemplateSite::Attribute(AttributePath::top_level(NameBuf::new("temperature").unwrap()))
        ));
        assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Run(RunCode::MappingUnusable));
        assert!(compiled.is_empty());
    }

    #[test]
    fn a_mapping_declaring_a_transformation_its_type_does_not_admit_fails_to_load_naming_the_attribute() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("building.json5");
        fs::write(
            &path,
            r#"{
                version: "v4",
                dataModel: "Building",
                identity: { entityName: "B-{{ id }}" },
                attributes: { owner: { type: "Relationship", source: "{{ owner }}", target: { entity: "Organization" }, transformation: "string" } },
            }"#,
        )
        .unwrap();
        let binding = MappingBinding::Single { mapping: path };

        let mut compiled = IndexMap::new();
        let Err(error) = build_router(&binding, &mut compiled, &mut TemplateRunner::new()) else {
            panic!("a mapping declaring a transformation its type does not admit must not build a router");
        };
        let diagnostic = from_error(Severity::Error, DiagnosticCode::from(&error), &error).build();

        assert!(matches!(
            &error,
            PipelineError::Mapping(MappingError::TransformationNotAdmitted { attribute, .. }) if attribute.as_str() == "owner"
        ));
        assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Run(RunCode::MappingUnusable));
        assert_eq!(
            diagnostic.headline(),
            r#"Attribute `owner` (Relationship, read from a `source`) cannot take `transformation: "string"`; remove the transformation: this declaration takes none"#
        );
        assert!(compiled.is_empty());
    }

    #[test]
    fn a_mapping_with_an_illegal_literal_scope_fails_to_load_as_an_unusable_mapping_naming_the_scope() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("m.json5");
        fs::write(
            &path,
            r#"{ version: "v4", dataModel: "Thing", identity: { entityName: "{{ id }}" }, scope: "/Novo-mesto", attributes: { name: { source: "{{ id }}" } } }"#,
        )
        .unwrap();
        let binding = MappingBinding::Single { mapping: path.clone() };

        let mut compiled = IndexMap::new();
        let Err(error) = build_router(&binding, &mut compiled, &mut TemplateRunner::new()) else {
            panic!("a mapping with an illegal literal scope must not build a router");
        };
        let diagnostic = from_error(Severity::Error, DiagnosticCode::from(&error), &error).build();
        let directory = dir.path().display().to_string();

        assert!(matches!(
            &error,
            PipelineError::Mapping(MappingError::UnwritableScope { location, .. })
                if *location.root.document == *path && location.site == TemplateSite::Scope
        ));
        assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Run(RunCode::MappingUnusable));
        assert_eq!(
            diagnostic.headline().replace(&directory, "<dir>"),
            "The scope template in the mapping document at '<dir>/m.json5' can never be an entity's scope"
        );
        assert_eq!(
            diagnostic.causes().iter().map(Cause::as_str).collect::<Vec<_>>(),
            vec![
                "'/Novo-mesto' is not a legal NGSI-LD scope: a scope is one or more '/'-separated levels, each starting with a Unicode letter and continuing with Unicode letters, numbers or underscores (ETSI GS CIM 009 v1.9.1 clause 4.18)"
            ]
        );
        assert!(compiled.is_empty());
    }

    /// The headline and cause chain a mapping whose `temperature` attribute has `source` fails to
    /// load with, the temporary directory written as `<dir>`: what the CLI prints, the concise form
    /// showing the headline and the first cause, the verbose form every cause.
    fn load_failure(source: &str) -> (String, Vec<String>) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("sensor.json5");
        fs::write(
            &path,
            format!(r#"{{ version: "v4", dataModel: "Sensor", identity: {{ entityName: "S-{{{{ id }}}}" }}, attributes: {{ temperature: {{ source: "{source}" }} }} }}"#),
        )
        .unwrap();
        let binding = MappingBinding::Single { mapping: path };

        let Err(error) = build_router(&binding, &mut IndexMap::new(), &mut TemplateRunner::new()) else {
            panic!("a mapping with an uncompilable template must not build a router");
        };
        let diagnostic = from_error(Severity::Error, DiagnosticCode::from(&error), &error).build();
        let directory = dir.path().display().to_string();

        (
            diagnostic.headline().replace(&directory, "<dir>"),
            diagnostic.causes().iter().map(|cause| cause.as_str().to_string()).collect(),
        )
    }

    /// The headline every load failure of the `temperature` attribute carries.
    const TEMPERATURE_HEADLINE: &str = "The attribute `temperature` template in the mapping document at '<dir>/sensor.json5' cannot be compiled";

    #[test]
    fn a_hyphenated_name_fails_to_load_with_both_spellings_as_the_hint() {
        assert_eq!(
            load_failure("{{ station-id }}"),
            (
                TEMPERATURE_HEADLINE.to_string(),
                vec![
                    "`station-id` in `{{ station-id }}` is ambiguous: write `this['station-id']` to read the field, or `station - id` to subtract".to_string()
                ]
            )
        );
    }

    #[test]
    fn a_non_ascii_name_in_an_expression_fails_to_load_with_the_bracketed_spelling_then_teras_report() {
        assert_eq!(
            load_failure("{{ čas | upper }}"),
            (
                TEMPERATURE_HEADLINE.to_string(),
                vec![
                    "`čas` in `{{ čas | upper }}` is not a name Tera can read: write `this['čas']` to read the field".to_string(),
                    "Tera: Unexpected character at column 4".to_string(),
                ]
            )
        );
    }

    #[test]
    fn an_unclosed_expression_fails_to_load_naming_the_delimiter_and_never_the_registration_digest() {
        assert_eq!(
            load_failure("{{ t | upper "),
            (
                TEMPERATURE_HEADLINE.to_string(),
                vec![
                    "`{{` opened at column 1 of `{{ t | upper ` is never closed: close it with `}}`".to_string(),
                    "Tera: Unexpected end of input at column 13".to_string(),
                ]
            )
        );
    }

    #[test]
    fn a_missing_end_tag_fails_to_load_naming_the_open_block() {
        assert_eq!(
            load_failure("{% if t %}{{ t | upper }}").1,
            vec![
                "`{% if %}` opened at column 1 of `{% if t %}{{ t | upper }}` is never closed: add `{% endif %}`".to_string(),
                "Tera: Unexpected end of input at column 26".to_string(),
            ]
        );
    }

    #[test]
    fn a_misspelt_filter_fails_to_load_suggesting_the_registered_one() {
        assert_eq!(
            load_failure("{{ t | uper }}").1,
            vec![
                "Unknown filter `uper` in `{{ t | uper }}`: did you mean `upper`?".to_string(),
                "Tera: Unknown filter `uper` at column 8".to_string(),
            ]
        );
    }
}
