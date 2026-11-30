use crate::{input_config::InputConfig, local_context_error::LocalContextError};
use cassiopeia_common::context::mode::AtContextMode;
use cassiopeia_diagnostic::{
    code::{context_code::ContextCode, diagnostic_code::DiagnosticCode},
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};
use cassiopeia_expander::router::MappingRouter;
use cassiopeia_mapping::compiled::{compiled_entity_template::CompiledEntityTemplate, compiled_mapping::CompiledMapping};
use cassiopeia_ngsi_ld::{
    data_models::DataModels,
    entity::context::{ContextSource, NgsiLdContext, NgsiLdContextEntry},
    qualified_data_model::QualifiedDataModel,
    typing::Typing,
};
use cassiopeia_reporter::reporter::DiagnosticSink;
use cassiopeia_smart_data_models::{
    catalog::{Caching, Catalog},
    schema_id::SchemaId,
    store::file_system::FileSystemStore,
};
use std::{cell::OnceCell, collections::HashMap, error::Error, fs, path::Path, sync::Arc};
use url::Url;

/// Resolves the `@context` to attach to a run's entities from its loaded mappings.
///
/// The context of each entity template is resolved under the mode of its input, or the run's
/// `global_mode` when the input sets none: no context, an explicit URL, a local document, or, in the
/// `default` mode, the context the Smart Data Models catalog publishes for each data model the
/// template follows. When every template resolves to the same context, the run attaches it to every
/// entity as a [`ContextSource::Static`], or attaches none, either of which still lets a broker be
/// sent it as a `Link` header; otherwise each template's context is looked up by its typing, its type
/// and data models, in a [`ContextSource::PerTyping`]. A catalog lookup that fails is reported and
/// skipped: the catalog may simply not publish a context for the model.
///
/// # Errors
///
/// Returns [`LocalContextError`] when a local `@context` file the run asked for cannot be read or
/// is not a usable JSON-LD context document. Writing without it would change what the data means.
pub(crate) fn resolve_context_source(
    loaded: &[(&InputConfig, MappingRouter)],
    global_mode: &AtContextMode,
    schemas_folder: &Path,
    sink: &dyn DiagnosticSink,
) -> Result<ContextSource, LocalContextError> {
    let templates = loaded.iter().flat_map(|(input, router)| {
        let mode = input.context_mode.as_ref().unwrap_or(global_mode);
        router
            .mappings()
            .into_iter()
            .flat_map(|mapping: &Arc<CompiledMapping>| mapping.own_entities())
            .map(move |template| (mode, template.as_ref()))
    });
    resolve_templates(templates, schemas_folder, sink)
}

/// Resolves the context of each entity template `templates` pairs with its mode, into the source the
/// run's writer attaches contexts from.
///
/// # Errors
///
/// Returns [`LocalContextError`] for a local `@context` file that cannot be used.
fn resolve_templates<'a>(
    templates: impl IntoIterator<Item = (&'a AtContextMode, &'a CompiledEntityTemplate)>,
    schemas_folder: &Path,
    sink: &dyn DiagnosticSink,
) -> Result<ContextSource, LocalContextError> {
    let catalog = CatalogContexts::new(schemas_folder, sink);
    let resolved = templates
        .into_iter()
        .map(|(mode, template)| Ok((template, resolve_for_mode(mode, template, &catalog)?)))
        .collect::<Result<Vec<_>, LocalContextError>>()?;
    Ok(context_source(resolved))
}

/// The source attaching the context each template resolved to: one context for every entity when
/// every template resolved to the same one, and otherwise one per typing.
fn context_source(resolved: Vec<(&CompiledEntityTemplate, Option<NgsiLdContext>)>) -> ContextSource {
    let shared = resolved
        .split_first()
        .is_none_or(|((_, first), rest)| rest.iter().all(|(_, context)| context == first));
    if shared {
        return match resolved.into_iter().next() {
            Some((_, Some(context))) => ContextSource::Static(context),
            Some((_, None)) | None => ContextSource::None,
        };
    }

    let map: HashMap<Arc<Typing>, NgsiLdContext> = resolved
        .into_iter()
        // The map shares each template's typing, which only bumps its reference count.
        .filter_map(|(template, context)| Some((Arc::clone(template.typing()), context?)))
        .collect();
    ContextSource::PerTyping(map)
}

/// Resolves one entity template's `@context` according to its input's mode.
fn resolve_for_mode(
    mode: &AtContextMode,
    template: &CompiledEntityTemplate,
    catalog: &CatalogContexts<'_>,
) -> Result<Option<NgsiLdContext>, LocalContextError> {
    match mode {
        AtContextMode::None => Ok(None),
        AtContextMode::Explicit(url) => Ok(Some(NgsiLdContext::remote(url.clone()))),
        AtContextMode::Default => Ok(catalog.context_of(template.data_models())),
        AtContextMode::Local(path) => resolve_local(path).map(Some),
    }
}

/// The contexts the Smart Data Models catalog in the schemas folder publishes, opened on the first
/// lookup a template needs and kept for the rest of the run, so a run whose templates follow no data
/// model never opens it.
struct CatalogContexts<'a> {
    /// The folder holding the catalog.
    schemas_folder: &'a Path,
    /// Where a lookup that degrades is reported.
    sink: &'a dyn DiagnosticSink,
    /// The catalog, or `None` once it was found unavailable.
    catalog: OnceCell<Option<Catalog<FileSystemStore>>>,
}

impl<'a> CatalogContexts<'a> {
    /// The catalog in `schemas_folder`, not opened yet, reporting to `sink`.
    const fn new(schemas_folder: &'a Path, sink: &'a dyn DiagnosticSink) -> CatalogContexts<'a> {
        CatalogContexts {
            schemas_folder,
            sink,
            catalog: OnceCell::new(),
        }
    }

    /// The context an entity following `data_models` is written with: the context each model's
    /// subject repository publishes, in declaration order and each once, as one entry or an ordered
    /// array of them (ETSI GS CIM 009 v1.9.1 clause 4.4), or none when no model has one.
    fn context_of(&self, data_models: &DataModels) -> Option<NgsiLdContext> {
        if data_models.is_empty() {
            return None;
        }
        let catalog = self.catalog()?;
        let mut urls: Vec<Url> = Vec::with_capacity(data_models.iter().len());
        for url in data_models.iter().filter_map(|model| self.url_of(catalog, model)) {
            if !urls.contains(&url) {
                urls.push(url);
            }
        }
        match urls.len() {
            0 => None,
            1 => urls.pop().map(NgsiLdContext::remote),
            _ => Some(NgsiLdContext::List(urls.into_iter().map(NgsiLdContextEntry::Remote).collect())),
        }
    }

    /// The catalog, opened on first use, or `None` when it is unavailable, which is reported once.
    fn catalog(&self) -> Option<&Catalog<FileSystemStore>> {
        self.catalog
            .get_or_init(|| match FileSystemStore::new(self.schemas_folder) {
                Ok(store) => Some(Catalog::new(store, Caching::Enabled)),
                Err(error) => {
                    degraded(
                        self.sink,
                        ContextCode::StoreUnavailable,
                        "Cannot resolve the @context: the schema store is unavailable".to_owned(),
                        &error,
                    );
                    None
                }
            })
            .as_ref()
    }

    /// The URL of the context the catalog publishes for `model`, if it publishes one.
    fn url_of(&self, catalog: &Catalog<FileSystemStore>, model: &QualifiedDataModel) -> Option<Url> {
        let id = match SchemaId::try_from(model) {
            Ok(id) => id,
            Err(error) => {
                degraded(
                    self.sink,
                    ContextCode::ModelIdInvalid,
                    format!("Cannot resolve the @context: '{model}' is not a valid model id"),
                    &error,
                );
                return None;
            }
        };
        match catalog.get_context_url(&id) {
            Ok(url) => url,
            Err(error) => {
                degraded(
                    self.sink,
                    ContextCode::LookupFailed,
                    format!("Cannot look up the @context for '{model}'; continuing without it"),
                    &error,
                );
                None
            }
        }
    }
}

/// Reports one degradation of the run's `@context`, which is never fatal: an entity without a
/// context is still an entity.
fn degraded(sink: &dyn DiagnosticSink, code: ContextCode, headline: String, error: &dyn Error) {
    sink.report(
        &DiagnosticBuilder::new(Severity::Warning, DiagnosticCode::Context(code), headline)
            .because(error)
            .build(),
    );
}

/// Reads a local `.jsonld` file and extracts its `@context` value.
fn resolve_local(path: &Path) -> Result<NgsiLdContext, LocalContextError> {
    let text = fs::read_to_string(path).map_err(|source| LocalContextError::Unreadable {
        path: path.to_path_buf(),
        source,
    })?;
    NgsiLdContext::from_document(&text).map_err(|source| LocalContextError::Unusable {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use crate::context_resolution::resolve_templates;
    use cassiopeia_common::context::mode::AtContextMode;
    use cassiopeia_mapping::{compiled::compiled_mapping::CompiledMapping, template::runner::TemplateRunner};
    use cassiopeia_mapping_v5::read::compile;
    use cassiopeia_ngsi_ld::{
        entity::context::{ContextSource, NgsiLdContext, NgsiLdContextEntry},
        typings::Typings,
    };
    use cassiopeia_reporter::backend::noop::NoopReporter;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{borrow::Cow, fs, path::Path, sync::Arc};
    use temp_dir::TempDir;
    use url::Url;

    static NOOP: NoopReporter = NoopReporter::new();

    /// The context URL the fixture catalog publishes for the subject `subject`.
    fn context_url(subject: &str) -> Url {
        Url::parse(&format!("https://contexts.example.org/{subject}/context.jsonld")).unwrap()
    }

    /// A schemas folder whose catalog publishes a context for each of five models, each its own.
    fn catalog() -> TempDir {
        let folder = TempDir::new().unwrap();
        let contexts: serde_json::Map<String, serde_json::Value> = [
            ("dataModel.Building/Building", "Building"),
            ("dataModel.S4BLDG/Building", "S4BLDG"),
            ("dataModel.UrbanMobility/GtfsStop", "UrbanMobility"),
            ("dataModel.Weather/WeatherObserved", "Weather"),
            ("dataModel.PointOfInterest/PointOfInterest", "PointOfInterest"),
        ]
        .into_iter()
        .map(|(model, subject)| (model.to_owned(), json!(context_url(subject).as_str())))
        .collect();
        fs::write(folder.path().join("manifest.json"), json!({ "models": [], "contexts": contexts }).to_string()).unwrap();
        folder
    }

    /// The mapping format v5 document of the entity templates `templates`, each a label and the
    /// members beside its `id`.
    fn mapping(templates: &[(&str, &str)]) -> CompiledMapping {
        let entities = templates
            .iter()
            .map(|(label, members)| format!(r#"{label}: {{ id: "urn:ngsi-ld:{label}:{{{{ id }}}}", {members} }}"#))
            .collect::<Vec<_>>()
            .join(", ");
        compile(
            &format!(r#"{{ version: "v5", entities: {{ {entities} }} }}"#),
            Path::new("m.json5"),
            &mut TemplateRunner::new(),
        )
        .unwrap()
        .0
    }

    /// The context source the templates of `mapping` resolve to under `mode`, against the fixture
    /// catalog.
    fn resolved(mapping: &CompiledMapping, mode: &AtContextMode) -> ContextSource {
        let folder = catalog();
        resolve_templates(mapping.own_entities().map(|template| (mode, template.as_ref())), folder.path(), &NOOP).unwrap()
    }

    /// The typings of the templates labelled `labels` of `mapping`, in order.
    fn typings_of(mapping: &CompiledMapping, labels: &[&str]) -> Typings {
        labels
            .iter()
            .map(|label| Arc::clone(mapping.entities().iter().find(|template| template.label().as_str() == *label).unwrap().typing()))
            .collect()
    }

    /// The context `source` attaches to an entity of the template labelled `label` of `mapping`.
    fn context_for(source: &ContextSource, mapping: &CompiledMapping, label: &str) -> Option<NgsiLdContext> {
        source.resolve_all(&typings_of(mapping, &[label])).map(Cow::into_owned)
    }

    #[test]
    fn one_template_following_a_model_in_the_default_mode_attaches_the_model_s_context_to_every_entity() {
        let source = resolved(
            &mapping(&[("stop", r#"dataModel: "dataModel.UrbanMobility/GtfsStop""#)]),
            &AtContextMode::Default,
        );

        assert!(matches!(source, ContextSource::Static(context) if context == NgsiLdContext::remote(context_url("UrbanMobility"))));
    }

    #[test]
    fn two_templates_of_one_type_following_different_models_each_resolve_their_own_context() {
        let mapping = mapping(&[
            ("fiware", r#"dataModel: "dataModel.Building/Building""#),
            ("saref", r#"dataModel: "dataModel.S4BLDG/Building""#),
        ]);

        let source = resolved(&mapping, &AtContextMode::Default);

        assert!(matches!(source, ContextSource::PerTyping(_)));
        assert_eq!(context_for(&source, &mapping, "fiware"), Some(NgsiLdContext::remote(context_url("Building"))));
        assert_eq!(context_for(&source, &mapping, "saref"), Some(NgsiLdContext::remote(context_url("S4BLDG"))));
    }

    #[test]
    fn an_entity_two_templates_give_is_written_with_the_context_of_each_in_order() {
        let mapping = mapping(&[
            ("building", r#"dataModel: "dataModel.Building/Building""#),
            ("place", r#"dataModel: "dataModel.PointOfInterest/PointOfInterest""#),
        ]);

        let source = resolved(&mapping, &AtContextMode::Default);

        assert_eq!(
            source.resolve_all(&typings_of(&mapping, &["building", "place"])).map(Cow::into_owned),
            Some(NgsiLdContext::List(vec![
                NgsiLdContextEntry::Remote(context_url("Building")),
                NgsiLdContextEntry::Remote(context_url("PointOfInterest")),
            ]))
        );
    }

    #[test]
    fn a_template_following_no_model_has_no_context_in_the_default_mode() {
        let source = resolved(&mapping(&[("building", r#"type: "Building""#)]), &AtContextMode::Default);

        assert!(matches!(source, ContextSource::None));
    }

    #[test]
    fn a_template_following_two_models_is_written_with_both_contexts_in_declaration_order() {
        let source = resolved(
            &mapping(&[(
                "venue",
                r#"dataModel: ["dataModel.Building/Building", "dataModel.PointOfInterest/PointOfInterest"]"#,
            )]),
            &AtContextMode::Default,
        );

        let ContextSource::Static(context) = source else {
            panic!("expected one context for every entity");
        };
        assert_eq!(
            context,
            NgsiLdContext::List(vec![
                NgsiLdContextEntry::Remote(context_url("Building")),
                NgsiLdContextEntry::Remote(context_url("PointOfInterest"))
            ])
        );
    }

    #[test]
    fn no_template_has_a_context_in_the_none_mode() {
        let source = resolved(&mapping(&[("stop", r#"dataModel: "dataModel.UrbanMobility/GtfsStop""#)]), &AtContextMode::None);

        assert!(matches!(source, ContextSource::None));
    }
}
