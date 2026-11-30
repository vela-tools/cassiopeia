use crate::{end_to_end::golden::case::GoldenCase, mapping_loading::load_mapping};
use cassiopeia_mapping::template::runner::TemplateRunner;
use mockito::{Matcher, Mock, ServerGuard};
use serde_json::{Map, json};
use std::{fs, path::Path};
use temp_dir::TempDir;

/// The member every schema of the catalog requires, which no entity holds, so each entity is
/// reported under every schema it is checked against.
const REQUIRED_MEMBER: &str = "resolvedSchemaMarker";

/// A Smart Data Models catalog written for the entity templates of one golden case: a `@context` of
/// its own for every model a template follows, and a schema no entity conforms to for every model and
/// every type, so a run names in what it writes which `@context` each entity resolved, and in what it
/// reports which schemas it was checked against.
///
/// Each `@context` is served by a local server, since a run fetches the `@context` of an entity
/// template that declares a `valueType` to expand it, and a migrated mapping declares the `valueType`
/// a v4 time transformation implies.
pub(crate) struct ResolutionCatalog {
    /// The schemas folder holding the catalog.
    folder: TempDir,
    /// The response serving each `@context`, which the server answers only while it is kept, and
    /// which goes before the server it is registered with.
    _contexts: Mock,
    /// The server every `@context` of the catalog is published at.
    _server: ServerGuard,
}

impl ResolutionCatalog {
    /// The catalog for every entity template of every mapping `case` names, each mapping read as a
    /// run reads it.
    pub(crate) fn for_case(case: &GoldenCase) -> ResolutionCatalog {
        let mut server = mockito::Server::new();
        let contexts_served = server
            .mock("GET", Matcher::Any)
            .with_header("content-type", "application/ld+json")
            .with_body(json!({ "@context": {} }).to_string())
            .create();
        let folder = TempDir::new().unwrap();
        let schemas = folder.path();
        let mut contexts = Map::new();
        let mut runner = TemplateRunner::new();
        // A mapping that does not load writes nothing, so it names no model or type to publish.
        let loaded = case
            .mapping_paths()
            .into_iter()
            .filter_map(|written| load_mapping(&case.directory().join(written), &mut runner).ok());
        for loaded in loaded {
            for template in loaded.mapping.entities() {
                write_schema(schemas, &template.entity_type().first().to_string());
                for model in template.data_models() {
                    write_schema(schemas, &model.to_string());
                    contexts.insert(model.to_string(), json!(format!("{}/{model}/context.jsonld", server.url())));
                }
            }
        }
        fs::write(schemas.join("manifest.json"), json!({ "models": [], "contexts": contexts }).to_string()).unwrap();
        ResolutionCatalog {
            folder,
            _contexts: contexts_served,
            _server: server,
        }
    }

    /// The schemas folder holding the catalog.
    pub(crate) fn schemas(&self) -> &Path {
        self.folder.path()
    }
}

/// Writes into `schemas` the schema stored under `stem`, a model such as `dataModel.OCF/Sensor` or a
/// type such as `Sensor`, which requires [`REQUIRED_MEMBER`].
fn write_schema(schemas: &Path, stem: &str) {
    let schema = schemas.join(format!("{stem}.json"));
    fs::create_dir_all(schema.parent().unwrap()).unwrap();
    fs::write(schema, json!({ "type": "object", "required": [REQUIRED_MEMBER] }).to_string()).unwrap();
}

#[cfg(test)]
mod tests {
    use crate::end_to_end::golden::{CORPUS, case::GoldenCase, resolution_catalog::ResolutionCatalog};
    use serde_json::Value;
    use std::{fs, path::Path};

    #[test]
    fn the_catalog_of_a_case_publishes_a_context_for_each_model_and_a_schema_for_each_model_and_type() {
        let corpus = Path::new(CORPUS).canonicalize().unwrap();
        let case = GoldenCase::read(&corpus, &corpus.join("sensorthings/guide-range/manifest.json5"));

        let catalog = ResolutionCatalog::for_case(&case);

        let manifest: Value = serde_json::from_str(&fs::read_to_string(catalog.schemas().join("manifest.json")).unwrap()).unwrap();
        let context = manifest["contexts"]["dataModel.Environment/AirQualityObserved"].as_str().unwrap();
        assert!(context.ends_with("/dataModel.Environment/AirQualityObserved/context.jsonld"), "{context}");
        assert!(catalog.schemas().join("dataModel.Environment/AirQualityObserved.json").exists());
        assert!(catalog.schemas().join("AirQualityObserved.json").exists());
    }
}
