use crate::{
    cli::{
        broker_option::BrokerOption,
        ngsi_v2::ScaffoldArgs,
        sample_size::DEFAULT_SAMPLE,
        scaffold_source::ScaffoldSource,
        validation_error::CliValidationError,
    },
    error::Result,
    ngsi_v2_broker_setup::{CommandBroker, command_broker},
};
use cassiopeia_cli::{
    ngsi_v2_broker_scaffold::scaffold_broker,
    ngsi_v2_scaffold::{ScaffoldOutcome, ScaffoldRequest, ScaffoldTarget, scaffold_snapshot},
};
use cassiopeia_collector::ngsi_v2::broker_requests::BrokerRequests;
use cassiopeia_ngsi_v2_scaffold::percent_decoding::PercentDecoding;
use std::{path::Path, sync::atomic::AtomicBool};

/// Runs `ngsi-v2 scaffold`: writes a first mapping of each entity type of the broker or the snapshot
/// `args` names, or of each type its `--type` names, into its `--output` folder, with the list that
/// routes each type to its mapping, decoding text values when `--percent-decode` asks it. The Smart
/// Data Models catalog kept in `schemas_folder`, when one was ever downloaded there, gives the notes
/// on the models of each type's name.
///
/// A broker is read in the tenant and the service paths `args` names, sampling up to `--sample`
/// entities of each type, 100 when it is absent, with the run's `User-Agent` and the
/// `--input-header` values on every request. Its requests end once the flag `stop_signals` gives is
/// raised, and `stop_signals` is called for a broker alone, since only its requests watch the flag:
/// a snapshot is read and written at once, and a stop signal ends the command as it ends any other.
/// A snapshot is read as it was collected, so the flags of a broker read are refused beside it.
///
/// # Errors
///
/// Returns [`CliValidationError::BrokerOptionWithSnapshot`] for a flag of a broker read beside a
/// snapshot, every error `stop_signals` returns, every error [`command_broker`] returns for the flags
/// of a broker read, and every [`CliError`](cassiopeia_cli::error::CliError) the scaffold fails with:
/// a broker or a snapshot that cannot be read, a `--type` the broker does not list or the snapshot
/// does not hold, a catalog that is there and cannot be read, a mapping the rules cannot write, a
/// file that is there already, and a file that cannot be written.
pub fn scaffold_mappings(args: &ScaffoldArgs, schemas_folder: &Path, stop_signals: fn() -> Result<&'static AtomicBool>) -> Result<ScaffoldOutcome> {
    let decoding = if args.percent_decode {
        PercentDecoding::Decoded
    } else {
        PercentDecoding::AsServed
    };
    let target = ScaffoldTarget {
        output: &args.output,
        types: &args.types,
        decoding,
        schemas_folder,
    };
    match &args.source {
        ScaffoldSource::Snapshot(snapshot) => {
            if let Some(option) = broker_option(args) {
                return Err(CliValidationError::BrokerOptionWithSnapshot { option }.into());
            }
            Ok(scaffold_snapshot(ScaffoldRequest { snapshot, target })?)
        }
        ScaffoldSource::Broker(root) => {
            let shutdown = stop_signals()?;
            // The broker owns its root, while the parsed command line keeps its own.
            let CommandBroker { broker, downloader } = command_broker(root.clone(), &args.broker, shutdown)?;
            let requests = BrokerRequests::new(&broker, downloader, shutdown);
            Ok(scaffold_broker(requests, args.sample.unwrap_or(DEFAULT_SAMPLE), target)?)
        }
    }
}

/// The first flag `args` gives that only a read of a broker takes, if any.
fn broker_option(args: &ScaffoldArgs) -> Option<BrokerOption> {
    [
        (args.broker.tenant.is_some(), BrokerOption::Tenant),
        (!args.broker.service_paths.is_empty(), BrokerOption::ServicePath),
        (!args.broker.headers.input_headers.is_empty(), BrokerOption::InputHeader),
        (args.sample.is_some(), BrokerOption::Sample),
    ]
    .into_iter()
    .find_map(|(given, option)| given.then_some(option))
}

#[cfg(test)]
mod tests {
    use crate::{
        cli::{broker_option::BrokerOption, ngsi_v2::test_scaffold_command::scaffold_args, validation_error::CliValidationError},
        error::{Error, Result},
        ngsi_v2_scaffold_setup::scaffold_mappings,
        test_broker::{TYPES_FIRST_PAGE, api_root, entities_request, fixture, madrid_air},
        test_shutdown::RUNNING,
    };
    use cassiopeia_cli::{error::CliError, ngsi_v2_scaffold::ScaffoldOutcome};
    use cassiopeia_collector::error::CollectorError;
    use cassiopeia_ngsi_ld::entity::{name::NameBuf, type_name::TypeName};
    use cassiopeia_ngsi_v2::{attribute_name::AttributeName, selection::entity_type_name::EntityTypeNameError};
    use cassiopeia_ngsi_v2_scaffold::{
        scaffold_note::{NotedMember, ScaffoldNote, Unsampled},
        type_notes::TypeNotes,
    };
    use mockito::{Matcher, Mock, ServerGuard};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::{
        fs::{read_dir, read_to_string},
        sync::atomic::{AtomicBool, Ordering},
    };
    use temp_dir::TempDir;

    /// A shutdown flag that the test of a stopped scaffold raises while the broker lists its types.
    static STOPPING: AtomicBool = AtomicBool::new(false);

    /// The entity types of `madrid-air-current.jsonl`, in the order a broker lists them.
    const TYPES: [&str; 3] = ["AirQualityObserved", "Alert", "Device"];

    /// The path and query of the request that asks a broker for its registrations.
    const REGISTRATIONS: &str = "/v2/registrations?limit=1";

    /// The path and query of the request that samples up to `limit` entities of `entity_type`.
    fn sample_request(entity_type: &str, limit: u16) -> String {
        entities_request(&format!("type={entity_type}&"), limit)
    }

    /// The entities of `madrid-air-current.jsonl` of the type `entity_type`, as a page of them.
    fn page_of(entity_type: &str) -> String {
        Value::Array(madrid_air().into_iter().filter(|entity| entity["type"] == entity_type).collect()).to_string()
    }

    /// The listing a broker that holds `madrid-air-current.jsonl` answers with.
    fn madrid_air_listing() -> Value {
        serde_json::from_str(&read_to_string(fixture("madrid-air-types.json")).unwrap()).unwrap()
    }

    /// Answers `request` once with `body`, when it carries `headers`, each a header's name and value.
    fn answer(server: &mut ServerGuard, request: &str, headers: &[(&str, &str)], body: String) -> Mock {
        headers
            .iter()
            .fold(server.mock("GET", request), |mock, (name, value)| mock.match_header(*name, *value))
            .with_body(body)
            .expect(1)
            .create()
    }

    /// Serves `listing`, and the sample of up to `limit` entities of each of `types` of
    /// `madrid-air-current.jsonl`, each once, to requests that carry `headers`.
    fn serve_broker(server: &mut ServerGuard, listing: &Value, types: &[&str], limit: u16, headers: &[(&str, &str)]) -> Vec<Mock> {
        let mut mocks = vec![answer(server, TYPES_FIRST_PAGE, headers, listing.to_string())];
        for entity_type in types {
            mocks.push(answer(server, &sample_request(entity_type, limit), headers, page_of(entity_type)));
        }
        mocks
    }

    /// Expects no request but those the mocks made before it wait for: made last, it answers any
    /// other, and fails its assertion then.
    fn no_other_request(server: &mut ServerGuard) -> Mock {
        server.mock("GET", Matcher::Any).expect(0).create()
    }

    /// Runs `cassiopeia ngsi-v2 scaffold {source} --output {dir}/{folder}` followed by `options`,
    /// with the schemas folder of `dir`, which holds no catalog, in a command nobody stops.
    fn scaffolded(dir: &TempDir, folder: &str, source: &str, options: &[&str]) -> Result<ScaffoldOutcome> {
        scaffolded_until(dir, folder, source, options, || Ok(&RUNNING))
    }

    /// Runs the command of [`scaffolded`] with the flag `stop_signals` gives.
    fn scaffolded_until(
        dir: &TempDir,
        folder: &str,
        source: &str,
        options: &[&str],
        stop_signals: fn() -> Result<&'static AtomicBool>,
    ) -> Result<ScaffoldOutcome> {
        let output = dir.path().join(folder);
        let arguments = [&[source, "--output", output.to_str().unwrap()][..], options].concat();
        scaffold_mappings(&scaffold_args(&arguments), &dir.path().join("schemas"), stop_signals)
    }

    /// Each file of the folder `folder` of `dir`, by name, with its text, sorted by name.
    fn files(dir: &TempDir, folder: &str) -> Vec<(String, String)> {
        let mut files: Vec<(String, String)> = read_dir(dir.path().join(folder))
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                (entry.file_name().to_string_lossy().into_owned(), read_to_string(entry.path()).unwrap())
            })
            .collect();
        files.sort();
        files
    }

    /// The notes of `outcome`, each as the line printed.
    fn note_lines(outcome: &ScaffoldOutcome) -> Vec<String> {
        outcome.notes.iter().flat_map(TypeNotes::lines).map(|line| line.to_string()).collect()
    }

    /// The notes of `outcome` on the type `entity_type`.
    fn notes_on<'o>(outcome: &'o ScaffoldOutcome, entity_type: &str) -> &'o [ScaffoldNote] {
        outcome
            .notes
            .iter()
            .find(|notes| notes.entity_type().as_str() == entity_type)
            .map_or(&[], TypeNotes::notes)
    }

    /// The text of the scaffold fixture `name`.
    fn scaffold_fixture(name: &str) -> String {
        read_to_string(fixture("scaffold").join(name)).unwrap()
    }

    /// The four files the scaffold writes from `madrid-air-current.jsonl`, by name.
    fn madrid_air_files() -> [(String, String); 4] {
        ["AirQualityObserved.json5", "Alert.json5", "Device.json5", "mappings.json5"].map(|name| (name.to_owned(), scaffold_fixture(name)))
    }

    /// The attribute `name`, as a note names it.
    fn attribute(name: &str) -> NotedMember {
        NotedMember::Attribute(AttributeName::from(name.to_owned()))
    }

    /// The note on the repaired name of `temperature-max` of `Device`.
    fn temperature_max_repaired() -> ScaffoldNote {
        ScaffoldNote::NameRepaired {
            member: attribute("temperature-max"),
            written: NameBuf::new("temperature_max").unwrap(),
        }
    }

    /// The listing of `A,B`, with a `Number` `n` and 3 entities, and of `Device` as `madrid-air`
    /// holds it.
    fn listing_with_a_comma() -> Value {
        json!([
            {"type": "A,B", "attrs": {"n": {"types": ["Number"]}}, "count": 3},
            madrid_air_listing()[2]
        ])
    }

    #[test]
    fn the_percent_decode_flag_decodes_text_values() {
        let device_name = |options: &[&str]| {
            let dir = TempDir::new().unwrap();
            let snapshot = fixture("madrid-air-current.jsonl");
            scaffolded(&dir, "out", snapshot.to_str().unwrap(), &[&["--type", "Device"][..], options].concat()).unwrap();
            read_to_string(dir.path().join("out").join("Device.json5"))
                .unwrap()
                .contains("{{ attributes.name.value | percent_decode }}")
        };

        assert!(device_name(&["--percent-decode"]));
        assert!(!device_name(&[]));
    }

    #[test]
    fn a_snapshot_scaffold_watches_no_stop_signal() {
        let dir = TempDir::new().unwrap();
        let snapshot = fixture("madrid-air-current.jsonl");

        scaffolded_until(&dir, "out", snapshot.to_str().unwrap(), &[], || {
            panic!("a snapshot scaffold asked for the stop signals")
        })
        .unwrap();

        assert_eq!(files(&dir, "out"), madrid_air_files());
    }

    #[test]
    fn scaffold_reads_a_broker_through_types_and_samples() {
        let mut server = mockito::Server::new();
        let mocks = serve_broker(&mut server, &madrid_air_listing(), &TYPES, 2, &[]);
        let other = no_other_request(&mut server);
        let dir = TempDir::new().unwrap();

        let from_broker = scaffolded(&dir, "broker", &api_root(&server), &["--sample", "2"]).unwrap();
        let from_snapshot = scaffolded(&dir, "snapshot", fixture("madrid-air-current.jsonl").to_str().unwrap(), &[]).unwrap();

        mocks.iter().for_each(Mock::assert);
        other.assert();
        assert_eq!(files(&dir, "broker"), files(&dir, "snapshot"));
        assert_eq!(files(&dir, "broker"), madrid_air_files());
        assert_eq!(note_lines(&from_broker), note_lines(&from_snapshot));
    }

    #[test]
    fn a_broker_is_sampled_a_hundred_entities_of_each_type_by_default() {
        let mut server = mockito::Server::new();
        let mocks = serve_broker(&mut server, &madrid_air_listing(), &TYPES, 100, &[]);
        let other = no_other_request(&mut server);
        let dir = TempDir::new().unwrap();

        scaffolded(&dir, "out", &api_root(&server), &[]).unwrap();

        mocks.iter().for_each(Mock::assert);
        other.assert();
    }

    #[test]
    fn an_older_broker_is_asked_for_its_registrations_around_each_sample() {
        let mut server = mockito::Server::new();
        let mut mocks = vec![answer(&mut server, TYPES_FIRST_PAGE, &[], madrid_air_listing().to_string())];
        let refused = read_to_string(fixture("skip-forwarding-refused.json")).unwrap();
        for entity_type in TYPES {
            let request = sample_request(entity_type, 100);
            mocks.push(server.mock("GET", request.as_str()).with_status(400).with_body(&refused).expect(1).create());
            let without_the_option = request.strip_suffix("&options=skipForwarding").unwrap();
            mocks.push(answer(&mut server, without_the_option, &[], page_of(entity_type)));
        }
        mocks.push(server.mock("GET", REGISTRATIONS).with_body("[]").expect(6).create());
        let other = no_other_request(&mut server);
        let dir = TempDir::new().unwrap();

        scaffolded(&dir, "out", &api_root(&server), &[]).unwrap();

        mocks.iter().for_each(Mock::assert);
        other.assert();
        assert_eq!(files(&dir, "out"), madrid_air_files());
    }

    #[test]
    fn a_named_type_alone_is_sampled_and_written() {
        let mut server = mockito::Server::new();
        let mocks = serve_broker(&mut server, &madrid_air_listing(), &["Device"], 100, &[]);
        let other = no_other_request(&mut server);
        let dir = TempDir::new().unwrap();

        scaffolded(&dir, "out", &api_root(&server), &["--type", "Device"]).unwrap();

        mocks.iter().for_each(Mock::assert);
        other.assert();
        assert_eq!(
            files(&dir, "out"),
            [
                ("Device.json5".to_owned(), scaffold_fixture("Device.json5")),
                (
                    "mappings.json5".to_owned(),
                    "[\n    { collection: \"Device\", mapping: \"Device.json5\" },\n]\n".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn what_the_listing_alone_knows_of_a_type_is_written_with_its_notes() {
        let mut listing = madrid_air_listing();
        listing[2]["count"] = json!(12);
        listing[2]["attrs"]["humidity"] = json!({"types": ["Number"]});
        listing[2]["attrs"]["refGateway"] = json!({"types": ["Relationship"]});
        let mut server = mockito::Server::new();
        let mocks = serve_broker(&mut server, &listing, &["Device"], 2, &[]);
        let dir = TempDir::new().unwrap();

        let outcome = scaffolded(&dir, "out", &api_root(&server), &["--type", "Device", "--sample", "2"]).unwrap();

        mocks.iter().for_each(Mock::assert);
        let temperature_max =
            "            temperature_max: { value: \"{% if attributes['temperature-max'] %}{{ attributes['temperature-max'].value }}{% endif %}\" },\n";
        let listed = "            humidity: { value: \"{{ attributes.humidity.value }}\" },\n            refGateway: { value: \"{{ attributes.refGateway.value }}\" },\n";
        assert_eq!(
            read_to_string(dir.path().join("out").join("Device.json5")).unwrap(),
            scaffold_fixture("Device.json5").replace(temperature_max, &format!("{temperature_max}{listed}"))
        );
        assert_eq!(
            notes_on(&outcome, "Device"),
            [
                ScaffoldNote::PartlySampled { sampled: 2, counted: 12 },
                temperature_max_repaired(),
                ScaffoldNote::ListedOnly { member: attribute("humidity") },
                ScaffoldNote::ListedRelationship {
                    member: attribute("refGateway")
                },
            ]
        );
    }

    #[test]
    fn every_request_carries_the_tenancy_and_the_command_s_headers() {
        let mut server = mockito::Server::new();
        let headers = [("fiware-service", "smartcity"), ("fiware-servicepath", "/Madrid/#"), ("x-auth-token", "t")];
        let mocks = serve_broker(&mut server, &madrid_air_listing(), &TYPES, 100, &headers);
        let other = no_other_request(&mut server);
        let dir = TempDir::new().unwrap();

        scaffolded(
            &dir,
            "out",
            &api_root(&server),
            &["--tenant", "smartcity", "--service-path", "/Madrid/#", "--input-header", "X-Auth-Token: t"],
        )
        .unwrap();

        mocks.iter().for_each(Mock::assert);
        other.assert();
    }

    #[test]
    fn a_type_no_request_can_ask_for_alone_is_written_from_the_listing() {
        let mut server = mockito::Server::new();
        let mocks = serve_broker(&mut server, &listing_with_a_comma(), &["Device"], 100, &[]);
        let other = no_other_request(&mut server);
        let dir = TempDir::new().unwrap();

        let outcome = scaffolded(&dir, "out", &api_root(&server), &[]).unwrap();

        mocks.iter().for_each(Mock::assert);
        other.assert();
        let a_b = scaffold_fixture("Alert.json5").replace("Alert", "A_B").replace(
            "            expiresAt: \"{{ entity.dateExpires }}\",\n            description: { value: \"{{ attributes.description.value }}\" },\n",
            "            n: { value: \"{{ attributes.n.value }}\" },\n",
        );
        assert_eq!(
            files(&dir, "out"),
            [
                ("A_B.json5".to_owned(), a_b),
                ("Device.json5".to_owned(), scaffold_fixture("Device.json5")),
                (
                    "mappings.json5".to_owned(),
                    "[\n    { collection: \"A,B\", mapping: \"A_B.json5\" },\n    { collection: \"Device\", mapping: \"Device.json5\" },\n]\n".to_owned()
                ),
            ]
        );
        assert_eq!(
            notes_on(&outcome, "A,B"),
            [
                ScaffoldNote::TypeRepaired {
                    written: TypeName::new("A_B").unwrap()
                },
                ScaffoldNote::NothingSampled {
                    reason: Unsampled::Unaskable(EntityTypeNameError::Comma { name: "A,B".into() })
                },
            ]
        );
    }

    #[test]
    fn a_named_type_no_request_can_ask_for_alone_is_listed_and_never_sampled() {
        let mut server = mockito::Server::new();
        let listed = answer(&mut server, TYPES_FIRST_PAGE, &[], listing_with_a_comma().to_string());
        let other = no_other_request(&mut server);
        let dir = TempDir::new().unwrap();

        scaffolded(&dir, "out", &api_root(&server), &["--type", "A,B"]).unwrap();

        listed.assert();
        other.assert();
        assert_eq!(
            files(&dir, "out").into_iter().map(|(name, _)| name).collect::<Vec<_>>(),
            ["A_B.json5", "mappings.json5"]
        );
    }

    #[test]
    fn a_type_the_broker_serves_no_entity_of_is_written_from_the_listing() {
        let mut server = mockito::Server::new();
        let mocks = [
            answer(&mut server, TYPES_FIRST_PAGE, &[], madrid_air_listing().to_string()),
            answer(&mut server, &sample_request("Device", 100), &[], "[]".to_owned()),
        ];
        let dir = TempDir::new().unwrap();

        let outcome = scaffolded(&dir, "out", &api_root(&server), &["--type", "Device"]).unwrap();

        mocks.iter().for_each(Mock::assert);
        assert_eq!(
            notes_on(&outcome, "Device"),
            [ScaffoldNote::NothingSampled { reason: Unsampled::NoneServed }, temperature_max_repaired()]
        );
    }

    #[test]
    fn a_failing_sample_names_its_request_and_writes_nothing() {
        let mut server = mockito::Server::new();
        let listed = answer(&mut server, TYPES_FIRST_PAGE, &[], madrid_air_listing().to_string());
        let failing = server
            .mock("GET", sample_request("AirQualityObserved", 100).as_str())
            .with_status(500)
            .expect(3)
            .create();
        let dir = TempDir::new().unwrap();

        let error = scaffolded(&dir, "out", &api_root(&server), &[]).unwrap_err();

        listed.assert();
        failing.assert();
        let request = format!("{}{}", server.url(), sample_request("AirQualityObserved", 100));
        assert!(
            matches!(&error, Error::Cli(CliError::RemoteRead(CollectorError::HttpStatus { url, .. })) if url.to_string() == request),
            "{error:?}"
        );
        assert!(!dir.path().join("out").exists());
    }

    #[test]
    fn a_scaffold_stopped_while_it_samples_writes_nothing() {
        let mut server = mockito::Server::new();
        let listing = madrid_air_listing().to_string();
        let listed = server
            .mock("GET", TYPES_FIRST_PAGE)
            .with_body_from_request(move |_| {
                STOPPING.store(true, Ordering::SeqCst);
                // The answer owns its body, while the mock keeps the listing for any later request.
                listing.clone().into_bytes()
            })
            .expect(1)
            .create();
        let other = no_other_request(&mut server);
        let dir = TempDir::new().unwrap();

        let error = scaffolded_until(&dir, "out", &api_root(&server), &[], || Ok(&STOPPING)).unwrap_err();

        listed.assert();
        other.assert();
        assert!(
            matches!(&error, Error::Cli(CliError::RemoteRead(CollectorError::Interrupted { .. }))),
            "{error:?}"
        );
        assert!(!dir.path().join("out").exists());
    }

    #[test]
    fn a_type_the_broker_does_not_list_is_refused_before_any_sample() {
        let mut server = mockito::Server::new();
        let listed = answer(&mut server, TYPES_FIRST_PAGE, &[], madrid_air_listing().to_string());
        let other = no_other_request(&mut server);
        let dir = TempDir::new().unwrap();

        let error = scaffolded(&dir, "out", &api_root(&server), &["--type", "Device", "--type", "Devise"]).unwrap_err();

        listed.assert();
        other.assert();
        assert!(
            matches!(&error, Error::Cli(CliError::TypeNotListed { entity_type }) if entity_type.as_str() == "Devise"),
            "{error:?}"
        );
        assert_eq!(error.to_string(), "The broker lists no entity type `Devise` that --type names");
        assert!(!dir.path().join("out").exists());
    }

    #[test]
    fn the_flags_of_a_broker_read_are_refused_beside_a_snapshot() {
        let snapshot = fixture("madrid-air-current.jsonl");
        for (options, refused) in [
            (["--tenant", "smartcity"], BrokerOption::Tenant),
            (["--service-path", "/Madrid"], BrokerOption::ServicePath),
            (["--input-header", "X-Auth-Token: t"], BrokerOption::InputHeader),
            (["--sample", "2"], BrokerOption::Sample),
        ] {
            let dir = TempDir::new().unwrap();

            let error = scaffolded(&dir, "out", snapshot.to_str().unwrap(), &options).unwrap_err();

            assert!(
                matches!(&error, Error::CliValidation(CliValidationError::BrokerOptionWithSnapshot { option }) if *option == refused),
                "{options:?}: {error:?}"
            );
            assert!(!dir.path().join("out").exists(), "{options:?}");
        }
    }
}
