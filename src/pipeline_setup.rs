use crate::{build_info::default_user_agent, cli::map::MapArgs, error::Result, manifest_build::manifest_from_map_args, pipeline_config::pipeline_config};
use cassiopeia_common::run_var::run_vars_to_map;
use cassiopeia_configuration::config::Config;
use cassiopeia_manifest::manifest::Manifest;
use cassiopeia_pipeline::{
    observer::{NoopObserver, RunObserver},
    pipeline::{Pipeline, ValidationOverrides},
};
use cassiopeia_reporter::reporter::Reporter;
use std::{
    env,
    sync::{Arc, atomic::AtomicBool},
};

/// Runs the `map` command: builds or loads the manifest, then drives the pipeline to completion, or
/// until `shutdown` is raised, when the current cycle ends at its next stopping point.
pub fn run_mapping(args: &MapArgs, config: &Config, reporter: &'static dyn Reporter, shutdown: &'static AtomicBool) -> Result<()> {
    args.validate()?;

    let manifest = load_or_build_manifest(args)?;
    let mut pipeline_config = pipeline_config(config, default_user_agent(), env::temp_dir());
    pipeline_config.mode = args.mode;

    // All inline-only, so they are `None` under `--manifest`, where the manifest's own `output`
    // supplies the equivalents instead.
    let validation = ValidationOverrides {
        report_path: args.validator.report.clone(),
        mode: args.validator.validation_mode,
        schema: args.validator.schema.clone(),
        representation: args.validator.representation,
    };
    let observer: Arc<dyn RunObserver> = Arc::new(NoopObserver);

    // The command line's `--var` values override the manifest's global `vars`; a per-input `vars`
    // still wins over both, resolved inside `from_manifest`.
    let cli_vars = run_vars_to_map(&args.var);

    let mut pipeline = Pipeline::from_manifest(&manifest, validation, cli_vars, pipeline_config, reporter, shutdown, observer)?;

    pipeline.run()?;

    Ok(())
}

/// Loads the manifest from `--manifest` when given, otherwise builds one from the input arguments.
fn load_or_build_manifest(args: &MapArgs) -> Result<Manifest> {
    match &args.manifest {
        Some(path) => Ok(Manifest::from_file(path)?),
        None => manifest_from_map_args(args),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        cli::{Cli, Commands},
        pipeline_setup::run_mapping,
    };
    use cassiopeia_configuration::config::Config;
    use cassiopeia_ngsi_v2::snapshot::reader::SnapshotReader;
    use cassiopeia_reporter::backend::noop::NoopReporter;
    use clap::Parser;
    use mockito::{Matcher, Mock, ServerGuard};
    use pretty_assertions::assert_eq;
    use serde_json::Value;
    use std::{
        fs::{self, File},
        io::BufReader,
        path::{Path, PathBuf},
        sync::atomic::AtomicBool,
    };
    use temp_dir::TempDir;

    /// A shutdown flag that is never raised, so every run ends on its own.
    static RUNNING: AtomicBool = AtomicBool::new(false);

    /// The reporter of every run, which keeps nothing: the tests read what a run wrote.
    static REPORTER: NoopReporter = NoopReporter::new();

    /// The folder of the NGSI-v2 fixtures the pipeline's end-to-end tests read.
    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/crates/cassiopeia-pipeline/tests/fixtures/ngsi-v2");

    /// The path and query of the first request of a read of every entity type with the default
    /// settings: no `type`, since the input's one mapping routes no type.
    const FIRST_PAGE: &str = "/v2/entities?attrs=dateCreated,dateModified,dateExpires,servicePath,*&metadata=dateCreated,dateModified,*&orderBy=dateCreated,id,type&limit=1000&options=skipForwarding";

    /// The ids the mapping `device.json5` gives the five entities of `madrid-air-current.jsonl`,
    /// ordered.
    const DEVICE_IDS: [&str; 5] = [
        "urn:ngsi-ld:AirQualityObserved:Madrid-28079008",
        "urn:ngsi-ld:Device:Madrid-28079004",
        "urn:ngsi-ld:Device:alert-7",
        "urn:ngsi-ld:Device:d-17",
        "urn:ngsi-ld:Device:d-18",
    ];

    /// The path of the NGSI-v2 fixture `name`.
    fn fixture(name: &str) -> PathBuf {
        Path::new(FIXTURES).join(name)
    }

    /// The API root of the broker `server` serves.
    fn api_root(server: &ServerGuard) -> String {
        format!("{}/v2", server.url())
    }

    /// Answers, once, [`FIRST_PAGE`] sent with `headers`, each a header's name and what its value
    /// matches, with the five entities of `madrid-air-current.jsonl`, as one page.
    fn serve_madrid_air(server: &mut ServerGuard, headers: Vec<(&str, Matcher)>) -> Mock {
        let (_, lines) = SnapshotReader::open(BufReader::new(File::open(fixture("madrid-air-current.jsonl")).unwrap())).unwrap();
        let entities: Vec<Value> = lines.map(|line| Value::Object(line.unwrap().1.into_entity())).collect();
        headers
            .into_iter()
            .fold(server.mock("GET", FIRST_PAGE), |mock, (name, value)| mock.match_header(name, value))
            .with_body(Value::Array(entities).to_string())
            .expect(1)
            .create()
    }

    /// Runs `cassiopeia map -t ngsi-v2 -i {input} -m device.json5`, followed by `options`, with
    /// folders of its own, and returns the entities it wrote, ordered by id.
    fn map_entities(input: &str, options: &[&str]) -> Vec<Value> {
        let folders = TempDir::new().unwrap();
        let mut config = Config::default();
        // The default folders are the user's, and may hold schemas or cursors of their own.
        config.schemas.folder = folders.child("schemas");
        config.cursors.folder = folders.child("cursors");
        let mapping = fixture("device.json5");
        let output = folders.child("out");
        let command_line = [
            "cassiopeia",
            "map",
            "-t",
            "ngsi-v2",
            "-i",
            input,
            "-m",
            mapping.to_str().unwrap(),
            "-o",
            output.to_str().unwrap(),
            "-C",
            "none",
        ]
        .into_iter()
        .chain(options.iter().copied());
        let Commands::Map(args) = Cli::try_parse_from(command_line).unwrap().command else {
            panic!("expected the map command");
        };

        run_mapping(&args, &config, &REPORTER, &RUNNING).unwrap();

        let mut entities: Vec<Value> = fs::read_dir(&output)
            .unwrap()
            .flat_map(|file| {
                let Value::Array(entities) = serde_json::from_str(&fs::read_to_string(file.unwrap().path()).unwrap()).unwrap() else {
                    panic!("an entity file holds a JSON array");
                };
                entities
            })
            .collect();
        entities.sort_by(|left, right| left["id"].as_str().cmp(&right["id"].as_str()));
        entities
    }

    #[test]
    fn an_inline_broker_run_writes_every_entity_through_the_one_mapping() {
        let mut server = mockito::Server::new();
        let page = serve_madrid_air(
            &mut server,
            vec![("fiware-service", Matcher::Missing), ("fiware-servicepath", Matcher::Missing)],
        );

        let entities = map_entities(&api_root(&server), &[]);

        page.assert();
        assert_eq!(entities.iter().map(|entity| entity["id"].as_str().unwrap()).collect::<Vec<_>>(), DEVICE_IDS);
        assert!(entities.iter().all(|entity| entity["type"] == "Device"), "{entities:?}");
    }

    #[test]
    fn an_inline_broker_run_sends_its_input_headers() {
        let mut server = mockito::Server::new();
        let page = serve_madrid_air(&mut server, vec![("x-auth-token", Matcher::Exact("t".to_owned()))]);

        map_entities(&api_root(&server), &["--input-header", "X-Auth-Token: t"]);

        page.assert();
    }

    #[test]
    fn an_inline_snapshot_run_writes_the_entities_the_broker_run_writes() {
        let mut server = mockito::Server::new();
        let page = serve_madrid_air(&mut server, Vec::new());
        let from_broker = map_entities(&api_root(&server), &[]);

        let from_snapshot = map_entities(fixture("madrid-air-current.jsonl").to_str().unwrap(), &[]);

        // The broker was asked once, by the broker run alone.
        page.assert();
        assert_eq!(from_snapshot, from_broker);
    }
}
