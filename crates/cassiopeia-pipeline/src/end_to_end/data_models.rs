//! Entity templates bound to Smart Data Models with `dataModel` run end to end: the type each model
//! gives, the schema each entity is checked against and the `@context` it is written with, all chosen
//! per entity template, never by type alone.

use crate::{
    end_to_end::harness::{RunBinding, RunOutcome, RunSchemas, RunSetup, attempt_setup_end_to_end, attempt_source_end_to_end},
    error::PipelineError,
};
use cassiopeia_common::store_kind::StoreKind;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use temp_dir::TempDir;

/// The models the fixture catalog publishes, each with the subject its context is published for and
/// the one member its schema requires.
const MODELS: [(&str, &str, &str); 5] = [
    ("dataModel.Building/Building", "Building", "height"),
    ("dataModel.S4BLDG/Building", "S4BLDG", "floors"),
    ("dataModel.UrbanMobility/GtfsStop", "UrbanMobility", "stopCode"),
    ("dataModel.Weather/WeatherObserved", "Weather", "temperature"),
    ("dataModel.PointOfInterest/PointOfInterest", "PointOfInterest", "category"),
];

/// A stop following the `GtfsStop` model, its type left to the model.
const STOP: &str = r#"{
    version: "v5",
    entities: {
        stop: { id: "urn:ngsi-ld:GtfsStop:{{ id }}", dataModel: "dataModel.UrbanMobility/GtfsStop", name: { value: "{{ name }}" } },
    },
}"#;

/// Two templates of the type `Building`, each following another model of that name.
const BUILDINGS: &str = r#"{
    version: "v5",
    entities: {
        fiware: { id: "urn:ngsi-ld:Building:fiware-{{ id }}", dataModel: "dataModel.Building/Building" },
        saref: { id: "urn:ngsi-ld:Building:saref-{{ id }}", type: "Building", dataModel: "dataModel.S4BLDG/Building" },
    },
}"#;

/// A building of a custom type, following no model.
const CUSTOM_BUILDING: &str = r#"{
    version: "v5",
    entities: {
        building: { id: "urn:ngsi-ld:Building:{{ id }}", type: "Building", name: { value: "{{ name }}" } },
    },
}"#;

/// A station whose type is written as the IRI the model is published at.
const IRI_STATION: &str = r#"{
    version: "v5",
    entities: {
        station: {
            id: "urn:ngsi-ld:WeatherObserved:{{ id }}",
            type: "https://smartdatamodels.org/dataModel.Weather/WeatherObserved",
            dataModel: "dataModel.Weather/WeatherObserved",
        },
    },
}"#;

/// A gauge following a model no catalog publishes.
const GAUGE: &str = r#"{
    version: "v5",
    entities: {
        gauge: { id: "urn:ngsi-ld:Gauge:{{ id }}", dataModel: "dataModel.Nope/Gauge" },
    },
}"#;

/// A venue following two models, its types left to them.
const VENUE: &str = r#"{
    version: "v5",
    entities: {
        venue: { id: "urn:ngsi-ld:Venue:{{ id }}", dataModel: ["dataModel.Building/Building", "dataModel.PointOfInterest/PointOfInterest"] },
    },
}"#;

/// The context URL the fixture catalog publishes for `subject`.
fn context_url(subject: &str) -> String {
    format!("https://contexts.example.org/{subject}/context.jsonld")
}

/// A run's own folder: a schemas folder whose catalog publishes a context and a schema for each of
/// [`MODELS`], and the record every run reads.
struct Fixture {
    folder: TempDir,
}

impl Fixture {
    fn new() -> Fixture {
        let folder = TempDir::new().unwrap();
        let schemas = folder.path().join("schemas");
        let mut contexts = serde_json::Map::new();
        for (model, subject, member) in MODELS {
            let (repository, name) = model.split_once('/').unwrap();
            fs::create_dir_all(schemas.join(repository)).unwrap();
            fs::write(
                schemas.join(repository).join(format!("{name}.json")),
                json!({ "type": "object", "required": [member] }).to_string(),
            )
            .unwrap();
            contexts.insert(model.to_owned(), json!(context_url(subject)));
        }
        fs::write(schemas.join("manifest.json"), json!({ "models": [], "contexts": contexts }).to_string()).unwrap();
        fs::write(folder.path().join("records.json"), json!([{ "id": "1", "name": "Centraal" }]).to_string()).unwrap();
        Fixture { folder }
    }

    fn schemas(&self) -> PathBuf {
        self.folder.path().join("schemas")
    }

    fn records(&self) -> PathBuf {
        self.folder.path().join("records.json")
    }

    fn report(&self) -> PathBuf {
        self.folder.path().join("report.json")
    }

    /// The `output` members writing the `context` mode, validating in `mode` into the report.
    fn output(&self, context: &str, mode: &str) -> String {
        format!(
            r#", context: "{context}", validation: {{ mode: "{mode}", report: "{}" }}"#,
            self.report().display()
        )
    }

    /// Runs `mapping` over the record with `output_extra` spliced into the output.
    fn attempt(&self, mapping: &'static str, output_extra: &str) -> (Result<(), PipelineError>, RunOutcome) {
        let schemas = self.schemas();
        attempt_source_end_to_end(
            StoreKind::DashMap,
            &self.records().display().to_string(),
            &RunBinding::Mapping(mapping),
            &RunSetup::files(&RunSchemas::Folder(&schemas), output_extra),
        )
    }

    /// Runs `mapping` over the record with `output_extra` spliced into the output, which must succeed.
    fn run(&self, mapping: &'static str, output_extra: &str) -> RunOutcome {
        let (result, outcome) = self.attempt(mapping, output_extra);
        result.unwrap();
        outcome
    }

    /// The schema each entry of the report names, entity by entity, or nothing when no report was
    /// written.
    fn reported(&self) -> Vec<(String, String)> {
        if !self.report().exists() {
            return Vec::new();
        }
        let report: Value = serde_json::from_str(&fs::read_to_string(self.report()).unwrap()).unwrap();
        report["failures"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| (entry["entityId"].as_str().unwrap().to_owned(), entry["schema"].as_str().unwrap().to_owned()))
            .collect()
    }
}

/// The written entity of id `id`.
fn entity<'a>(outcome: &'a RunOutcome, id: &str) -> &'a Value {
    outcome.entities.iter().find(|entity| entity["id"] == id).unwrap()
}

#[test]
fn a_template_following_a_model_is_of_its_type_written_with_its_context_and_checked_against_its_schema() {
    let fixture = Fixture::new();

    let outcome = fixture.run(STOP, &fixture.output("default", "warn"));

    let stop = entity(&outcome, "urn:ngsi-ld:GtfsStop:1");
    assert_eq!(stop["type"], json!("GtfsStop"));
    assert_eq!(stop["@context"], json!(context_url("UrbanMobility")));
    assert_eq!(
        fixture.reported(),
        [("urn:ngsi-ld:GtfsStop:1".to_owned(), "dataModel.UrbanMobility/GtfsStop".to_owned())]
    );
}

#[test]
fn two_templates_of_one_type_are_each_written_with_their_own_context_and_checked_against_their_own_schema() {
    let fixture = Fixture::new();

    let outcome = fixture.run(BUILDINGS, &fixture.output("default", "warn"));

    let fiware = entity(&outcome, "urn:ngsi-ld:Building:fiware-1");
    let saref = entity(&outcome, "urn:ngsi-ld:Building:saref-1");
    assert_eq!((&fiware["type"], &saref["type"]), (&json!("Building"), &json!("Building")));
    assert_eq!(fiware["@context"], json!(context_url("Building")));
    assert_eq!(saref["@context"], json!(context_url("S4BLDG")));
    let mut reported = fixture.reported();
    reported.sort();
    assert_eq!(
        reported,
        [
            ("urn:ngsi-ld:Building:fiware-1".to_owned(), "dataModel.Building/Building".to_owned()),
            ("urn:ngsi-ld:Building:saref-1".to_owned(), "dataModel.S4BLDG/Building".to_owned()),
        ]
    );
}

#[test]
fn a_template_of_a_custom_type_follows_no_model_so_it_has_no_context_and_no_schema() {
    let fixture = Fixture::new();

    let outcome = fixture.run(CUSTOM_BUILDING, &fixture.output("default", "warn"));

    assert_eq!(entity(&outcome, "urn:ngsi-ld:Building:1").get("@context"), None);
    assert_eq!(fixture.reported(), []);
}

#[test]
fn a_declared_iri_type_is_written_as_declared() {
    let fixture = Fixture::new();

    let outcome = fixture.run(IRI_STATION, &fixture.output("default", "warn"));

    assert_eq!(
        entity(&outcome, "urn:ngsi-ld:WeatherObserved:1")["type"],
        json!("https://smartdatamodels.org/dataModel.Weather/WeatherObserved")
    );
}

#[test]
fn a_model_without_a_schema_aborts_a_strict_run_naming_the_model_and_is_written_when_relaxed() {
    let fixture = Fixture::new();

    let (result, _) = fixture.attempt(GAUGE, &fixture.output("default", "fail"));
    let relaxed = fixture.run(GAUGE, &fixture.output("default", "warn"));

    let Err(error @ PipelineError::ValidationSchemaMissing { .. }) = result else {
        panic!("expected the run to abort for the missing schema");
    };
    assert!(error.to_string().contains("the schema of 'dataModel.Nope/Gauge' does not exist"), "{error}");
    assert_eq!(entity(&relaxed, "urn:ngsi-ld:Gauge:1")["type"], json!("Gauge"));
}

#[test]
fn a_template_following_two_models_is_of_both_types_written_with_both_contexts_and_checked_against_both_schemas() {
    let fixture = Fixture::new();

    let outcome = fixture.run(VENUE, &fixture.output("default", "warn"));

    let venue = entity(&outcome, "urn:ngsi-ld:Venue:1");
    assert_eq!(venue["type"], json!(["Building", "PointOfInterest"]));
    assert_eq!(venue["@context"], json!([context_url("Building"), context_url("PointOfInterest")]));
    assert_eq!(
        fixture.reported(),
        [
            ("urn:ngsi-ld:Venue:1".to_owned(), "dataModel.Building/Building".to_owned()),
            ("urn:ngsi-ld:Venue:1".to_owned(), "dataModel.PointOfInterest/PointOfInterest".to_owned()),
        ]
    );
}

#[test]
fn an_input_s_own_schema_overrides_the_schema_of_the_model() {
    let fixture = Fixture::new();
    let mapping = fixture.folder.path().join("stop.json5");
    fs::write(&mapping, STOP).unwrap();
    let own = fixture.folder.path().join("own.schema.json");
    fs::write(&own, json!({ "type": "object", "required": ["zone"] }).to_string()).unwrap();
    let declared = format!(
        r#"{{ source: "{}", mapping: "{}", schema: "{}" }}"#,
        fixture.records().display(),
        mapping.display(),
        own.display()
    );
    let schemas = fixture.schemas();
    let output = fixture.output("default", "warn");

    let (result, _) = attempt_setup_end_to_end(StoreKind::DashMap, &declared, &RunSetup::files(&RunSchemas::Folder(&schemas), &output));

    result.unwrap();
    assert_eq!(fixture.reported(), [("urn:ngsi-ld:GtfsStop:1".to_owned(), own.display().to_string())]);
}

#[test]
fn a_template_following_a_model_has_no_context_when_the_run_writes_none() {
    let fixture = Fixture::new();

    let outcome = fixture.run(STOP, &fixture.output("none", "warn"));

    let stop = entity(&outcome, "urn:ngsi-ld:GtfsStop:1");
    assert_eq!(stop["type"], json!("GtfsStop"));
    assert_eq!(stop.get("@context"), None);
}
