//! Turns the `map` and `manifest generate` command-line arguments into a manifest.
//!
//! Routing principle: every flag that shapes *this run* (where output goes: the destination and
//! its representation, tenant, user-agent, `@context`; how strictly it validates; and when and how
//! often it runs) is written into the manifest here. Flags that tune the *engine* itself (validator
//! representation, store backends, the memory profile) never touch the manifest; they become
//! [`ConfigOverride`](cassiopeia_configuration::overrides::ConfigOverride)s
//! in `config_overrides` instead. The two surfaces stay disjoint so a run's description and the
//! installation's tuning cannot bleed into each other.

use crate::{
    cli::{broker::BrokerArgs, manifest::ManifestGenArgs, map::MapArgs, validation_error::CliValidationError, validator::ValidatorArgs, writer::WriterArgs},
    error::Result,
    schedule_build::schedule_from_args,
};
use cassiopeia_common::{
    broker_atomicity::BrokerAtomicity,
    context::mode::AtContextMode,
    destination_kind::DestinationKind,
    file_framing::FileFraming,
    masked_url::MaskedUrl,
    request_header::RequestHeaders,
    run_var::run_vars_to_map,
};
use cassiopeia_manifest::{
    input::ManifestInput,
    inputs::Inputs,
    manifest::Manifest,
    mapping_binding::MappingBinding,
    output::{
        ManifestOutput,
        context_delivery::ContextDelivery,
        destination::Destination,
        temporal::{ManifestTemporal, TemporalRepresentation},
        validation::ManifestValidation,
    },
    version::Version,
};
use std::path::PathBuf;

/// Builds an in-memory manifest from the `map` command's input, output, and schedule arguments.
///
/// Only reached when `--manifest` is absent, so `--input` and `--mapping` are present by clap's
/// `required_unless_present` rule; the fallible unwraps guard that invariant without panicking. The
/// input is the one a manifest holding it loads to, so a URL given with `-t ngsi-v2` reads a broker,
/// and one given with `-t sensorthings` a server, each with the default settings, and is refused as
/// a manifest refuses it.
pub fn manifest_from_map_args(args: &MapArgs) -> Result<Manifest> {
    let source = args.input.clone().ok_or(CliValidationError::MissingInput)?;
    let mapping = args.mapping.clone().ok_or(CliValidationError::MissingMapping)?;

    let input = ManifestInput::builder()
        .source(source)
        .mapping_binding(MappingBinding::Single { mapping })
        .format(args.input_read.format_type.to_option())
        .build()
        .with_headers(args.input_read.headers.request_headers())?
        .checked()?;
    let inputs = Inputs::new(vec![input])?;

    let context = args.context.resolve()?;
    let output = build_output(&args.writer, context)?;
    let schedule = schedule_from_args(&args.schedule);

    // An inline run has no manifest file to carry `vars`, so any `--var` is baked in as the run's
    // global variables here; an empty set leaves the field off.
    let vars = run_vars_to_map(&args.var);

    Ok(Manifest::builder()
        .version(Version::V1)
        .inputs(inputs)
        .output(Some(output))
        .schedule(schedule)
        .on_failure(args.failure.on_failure)
        .vars((!vars.is_empty()).then_some(vars))
        .build())
}

/// Builds a manifest from the `manifest generate` arguments, to be written to a file.
pub fn manifest_from_gen_args(args: &ManifestGenArgs) -> Result<Manifest> {
    let input = ManifestInput::builder()
        .source(args.input.clone())
        .mapping_binding(MappingBinding::Single { mapping: args.mapping.clone() })
        .format(args.input_read.format_type.to_option())
        .build()
        .with_headers(args.input_read.headers.request_headers())?;
    // The manifest is written to a file and read back later, so the input is checked as reading it
    // back checks it. The manifest keeps the input as built: the one read back holds the default
    // settings of the server it reads, which would be written out as a block of settings nobody gave.
    input.clone().checked()?;
    let inputs = Inputs::new(vec![input])?;

    let output = build_gen_output(args)?;
    let schedule = schedule_from_args(&args.schedule);

    Ok(Manifest::builder()
        .version(Version::V1)
        .inputs(inputs)
        .output(Some(output))
        .schedule(schedule)
        .on_failure(args.failure.on_failure)
        .build())
}

/// Builds the manifest output from the `map` command's writer arguments and resolved `@context`.
fn build_output(writer: &WriterArgs, context: Option<AtContextMode>) -> Result<ManifestOutput> {
    let destination = build_destination(writer)?;

    Ok(ManifestOutput::builder()
        .destination(destination)
        .representation(writer.format.writer_representation)
        .context(context)
        // Opt-in: the flag's absence leaves `temporal` off the manifest, like the other output flags.
        .temporal(temporal_output(writer.format.temporal_representation))
        .build())
}

/// Builds the optional `output.temporal` object from the `--temporal-representation` flag.
fn temporal_output(representation: Option<TemporalRepresentation>) -> Option<ManifestTemporal> {
    representation.map(|representation| ManifestTemporal::builder().representation(representation).build())
}

/// Builds the destination from the `map` command's writer arguments.
fn build_destination(writer: &WriterArgs) -> Result<Destination> {
    destination(writer.writer_type, writer.output.clone(), writer.format.framing, &writer.broker)
}

/// Builds a destination from a resolved writer kind, file-output settings, and the broker flags.
///
/// This is the single bridge both `map` and `manifest generate` route through, so the two commands
/// map their (identical) broker flags the same way.
fn destination(kind: DestinationKind, output: Option<PathBuf>, framing: FileFraming, broker: &BrokerArgs) -> Result<Destination> {
    match kind {
        DestinationKind::File => Ok(Destination::file(output, framing)),
        DestinationKind::ContextBroker => broker_destination(broker),
    }
}

/// Builds a Context Broker destination from the shared broker flags.
fn broker_destination(broker: &BrokerArgs) -> Result<Destination> {
    // A URL given on the command line reads nothing from the environment, so it is masked as itself.
    let url = MaskedUrl::plain(broker.broker_url.clone().ok_or(CliValidationError::MissingBrokerUrl)?);

    Ok(Destination::ContextBroker {
        url,
        tenant: broker.tenant.clone(),
        user_agent: broker.user_agent.clone(),
        headers: RequestHeaders::new(broker.output_headers.clone()),
        context_delivery: ContextDelivery::from_link_header(broker.link_header),
        operation: broker.broker_operation,
        upsert_mode: broker.upsert_mode,
        attribute_overwrite: broker.attribute_overwrite,
        atomicity: BrokerAtomicity::from_flag(broker.atomic),
    })
}

/// Builds the manifest output from the `manifest generate` arguments.
///
/// The writer defaults to the file system, as `map`'s does, so the output flags given without `-w`
/// are recorded as `map` would apply them, and the generated manifest runs as `map` with the same
/// flags runs. The validation flags ride on the output section.
fn build_gen_output(args: &ManifestGenArgs) -> Result<ManifestOutput> {
    let context = args.context.resolve()?;
    let destination = destination(args.writer_type, args.output.clone(), args.format.framing, &args.broker)?;

    Ok(ManifestOutput::builder()
        .destination(destination)
        .representation(args.format.writer_representation)
        .context(context)
        .validation(validation_from_args(&args.validator))
        // Opt-in: the flag's absence leaves `temporal` off the manifest, like the other output flags.
        .temporal(temporal_output(args.format.temporal_representation))
        .build())
}

/// Builds the nested `output.validation` object from the validation flags, or `None` when no
/// validation flag was given, so a generated manifest records an empty `validation: {}` for none.
fn validation_from_args(validator: &ValidatorArgs) -> Option<ManifestValidation> {
    let any = validator.validation_mode.is_some() || validator.schema.is_some() || validator.representation.is_some() || validator.report.is_some();

    any.then(|| {
        ManifestValidation::builder()
            .mode(validator.validation_mode)
            .schema(validator.schema.clone())
            .representation(validator.representation)
            .report(validator.report.clone())
            .build()
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        cli::{
            Cli,
            Commands,
            manifest::{ManifestGenArgs, ManifestSubcommand},
            map::MapArgs,
        },
        error::Error,
        manifest_build::{build_destination, build_gen_output, manifest_from_gen_args, manifest_from_map_args},
    };
    use cassiopeia_common::{
        attribute_overwrite::AttributeOverwrite,
        broker_atomicity::BrokerAtomicity,
        broker_operation::BrokerOperationKind,
        context::mode::AtContextMode,
        file_framing::FileFraming,
        format::DataFormat,
        representation::NgsiLdRepresentation,
        request_header::RequestHeaders,
        schema_source::SchemaSource,
        upsert_mode::UpsertMode,
    };
    use cassiopeia_manifest::{
        error::ManifestError,
        failure_policy::FailurePolicy,
        input::ManifestInput,
        mapping_binding::MappingBinding,
        output::{
            ManifestOutput,
            destination::Destination,
            temporal::{ManifestTemporal, TemporalRepresentation},
            validation_mode::ValidationMode,
        },
    };
    use cassiopeia_ngsi_v2::{api_root::ApiRoot, broker::NgsiV2Broker, settings::ngsi_v2_settings::NgsiV2Settings};
    use cassiopeia_sensorthings::{service::SensorThingsService, service_root::ServiceRoot, settings::sensorthings_settings::SensorThingsSettings};
    use clap::Parser;
    use pretty_assertions::assert_eq;
    use std::path::{Path, PathBuf};
    use url::Url;

    /// Parses a `map` command line, returning its flattened arguments.
    fn map_args(command_line: &[&str]) -> MapArgs {
        let Commands::Map(args) = Cli::try_parse_from(command_line).unwrap().command else {
            panic!("expected the map command");
        };
        *args
    }

    /// Parses a `manifest generate` command line, returning its arguments.
    fn gen_args(command_line: &[&str]) -> ManifestGenArgs {
        let Commands::Manifest(command) = Cli::try_parse_from(command_line).unwrap().command else {
            panic!("expected the manifest command");
        };
        let ManifestSubcommand::Generate(args) = command.command;
        args
    }

    #[test]
    fn a_file_run_maps_its_framing_into_the_destination() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "file",
            "--output",
            "out",
            "--framing",
            "line-delimited",
        ]);

        match build_destination(&args.writer).unwrap() {
            Destination::File { framing, .. } => assert_eq!(framing, FileFraming::LineDelimited),
            Destination::ContextBroker { .. } => panic!("expected a file destination"),
        }
    }

    #[test]
    fn a_file_run_defaults_to_array_framing() {
        let args = map_args(&["cassiopeia", "map", "-i", "data.csv", "-m", "map.json5", "--writer", "file", "--output", "out"]);

        match build_destination(&args.writer).unwrap() {
            Destination::File { framing, .. } => assert_eq!(framing, FileFraming::Array),
            Destination::ContextBroker { .. } => panic!("expected a file destination"),
        }
    }

    #[test]
    fn a_broker_run_maps_its_operation_and_atomicity_into_the_destination() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "context-broker",
            "--broker-url",
            "http://localhost:1026/",
            "--broker-operation",
            "temporal",
            "--atomic",
        ]);

        match build_destination(&args.writer).unwrap() {
            Destination::ContextBroker { operation, atomicity, .. } => {
                assert_eq!(operation, BrokerOperationKind::Temporal);
                assert_eq!(atomicity, BrokerAtomicity::Atomic);
            }
            Destination::File { .. } => panic!("expected a broker destination"),
        }
    }

    #[test]
    fn a_broker_run_maps_an_updating_upsert_into_the_destination() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "context-broker",
            "--broker-url",
            "http://localhost:1026/",
            "--broker-operation",
            "upsert",
            "--upsert-mode",
            "update",
        ]);

        match build_destination(&args.writer).unwrap() {
            Destination::ContextBroker { operation, upsert_mode, .. } => {
                assert_eq!(operation, BrokerOperationKind::Upsert);
                assert_eq!(upsert_mode, UpsertMode::Update);
            }
            Destination::File { .. } => panic!("expected a broker destination"),
        }
    }

    #[test]
    fn a_broker_run_maps_a_no_overwrite_update_into_the_destination() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "context-broker",
            "--broker-url",
            "http://localhost:1026/",
            "--broker-operation",
            "update",
            "--attribute-overwrite",
            "no-overwrite",
        ]);

        match build_destination(&args.writer).unwrap() {
            Destination::ContextBroker {
                operation,
                attribute_overwrite,
                ..
            } => {
                assert_eq!(operation, BrokerOperationKind::Update);
                assert_eq!(attribute_overwrite, AttributeOverwrite::NoOverwrite);
            }
            Destination::File { .. } => panic!("expected a broker destination"),
        }
    }

    #[test]
    fn upsert_mode_on_a_file_run_is_rejected() {
        let result = Cli::try_parse_from([
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "file",
            "--output",
            "out",
            "--upsert-mode",
            "update",
        ]);

        assert!(result.is_err());
    }

    #[test]
    fn a_broker_run_defaults_to_upserting_and_streaming() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "context-broker",
            "--broker-url",
            "http://localhost:1026/",
        ]);

        match build_destination(&args.writer).unwrap() {
            Destination::ContextBroker {
                operation,
                upsert_mode,
                attribute_overwrite,
                atomicity,
                ..
            } => {
                assert_eq!(operation, BrokerOperationKind::Upsert);
                assert_eq!(upsert_mode, UpsertMode::Replace);
                assert_eq!(attribute_overwrite, AttributeOverwrite::Overwrite);
                assert_eq!(atomicity, BrokerAtomicity::Streaming);
            }
            Destination::File { .. } => panic!("expected a broker destination"),
        }
    }

    #[test]
    fn framing_on_a_broker_run_is_rejected() {
        let result = Cli::try_parse_from([
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "context-broker",
            "--broker-url",
            "http://localhost:1026/",
            "--framing",
            "line-delimited",
        ]);

        assert!(result.is_err());
    }

    #[test]
    fn atomic_on_a_file_run_is_rejected() {
        let result = Cli::try_parse_from([
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "file",
            "--output",
            "out",
            "--atomic",
        ]);

        assert!(result.is_err());
    }

    #[test]
    fn the_generate_command_mirrors_the_file_framing_flag() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "file",
            "--output",
            "out",
            "--framing",
            "line-delimited",
        ]);

        let output = build_gen_output(&args).unwrap();
        match output.destination() {
            Destination::File { framing, .. } => assert_eq!(*framing, FileFraming::LineDelimited),
            Destination::ContextBroker { .. } => panic!("expected a file destination"),
        }
    }

    #[test]
    fn the_generate_command_records_the_output_flags_given_without_a_writer_as_a_file_output() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "-o",
            "out",
            "-C",
            "none",
            "--framing",
            "line-delimited",
            "--writer-representation",
            "concise",
        ]);

        let manifest = manifest_from_gen_args(&args).unwrap();
        let output = manifest.output().as_ref().unwrap();

        match output.destination() {
            Destination::File { directory, framing } => {
                assert_eq!(directory.as_deref(), Some(Path::new("out")));
                assert_eq!(*framing, FileFraming::LineDelimited);
            }
            Destination::ContextBroker { .. } => panic!("expected a file destination"),
        }
        assert_eq!(*output.representation(), Some(NgsiLdRepresentation::Concise));
        assert_eq!(output.context(), &None);
    }

    #[test]
    fn the_generate_command_without_output_flags_records_the_default_context_on_a_file_output() {
        let args = gen_args(&["cassiopeia", "manifest", "generate", "-i", "data.csv", "-m", "map.json5"]);

        let output = build_gen_output(&args).unwrap();

        assert_eq!(output.destination(), &Destination::file(None, FileFraming::Array));
        assert_eq!(output.context(), &Some(AtContextMode::Default));
    }

    #[test]
    fn the_generate_command_mirrors_the_broker_flags() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "context-broker",
            "--broker-url",
            "http://localhost:1026/",
            "--broker-operation",
            "update",
            "--attribute-overwrite",
            "no-overwrite",
            "--atomic",
        ]);

        let output = build_gen_output(&args).unwrap();
        match output.destination() {
            Destination::ContextBroker {
                operation,
                attribute_overwrite,
                atomicity,
                ..
            } => {
                assert_eq!(*operation, BrokerOperationKind::Update);
                assert_eq!(*attribute_overwrite, AttributeOverwrite::NoOverwrite);
                assert_eq!(*atomicity, BrokerAtomicity::Atomic);
            }
            Destination::File { .. } => panic!("expected a broker destination"),
        }
    }

    #[test]
    fn the_generate_command_records_a_schedule() {
        let args = gen_args(&["cassiopeia", "manifest", "generate", "-i", "data.csv", "-m", "map.json5", "--every", "30s"]);

        let manifest = manifest_from_gen_args(&args).unwrap();

        assert!(manifest.schedule().is_some());
    }

    #[test]
    fn the_generate_command_records_a_validation_mode_on_the_output() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "file",
            "--output",
            "out",
            "--validation-mode",
            "fail",
        ]);

        let output = build_gen_output(&args).unwrap();

        assert_eq!(output.validation().as_ref().unwrap().mode(), &Some(ValidationMode::Fail));
    }

    #[test]
    fn the_generate_command_records_a_validation_schema_on_the_output() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "file",
            "--output",
            "out",
            "--validation-schema",
            "exoplanet.schema.json",
        ]);

        let output = build_gen_output(&args).unwrap();

        assert_eq!(
            output.validation().as_ref().unwrap().schema(),
            &Some(SchemaSource::Local(PathBuf::from("exoplanet.schema.json")))
        );
    }

    #[test]
    fn a_map_validation_schema_flag_parses_a_local_path() {
        let args = map_args(&["cassiopeia", "map", "-i", "data.csv", "-m", "map.json5", "--validation-schema", "./x.json"]);

        assert_eq!(args.validator.schema, Some(SchemaSource::Local(PathBuf::from("./x.json"))));
    }

    #[test]
    fn a_map_validation_schema_flag_parses_a_remote_url() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--validation-schema",
            "https://example.org/x.schema.json",
        ]);

        let Some(SchemaSource::Remote(url)) = args.validator.schema else {
            panic!("expected a remote schema source");
        };
        assert_eq!(url.as_str(), "https://example.org/x.schema.json");
    }

    #[test]
    fn the_generate_command_carries_a_broker_user_agent() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "context-broker",
            "--broker-url",
            "http://localhost:1026/",
            "--user-agent",
            "acme/2.0",
        ]);

        let output = build_gen_output(&args).unwrap();
        match output.destination() {
            Destination::ContextBroker { user_agent, .. } => {
                assert_eq!(user_agent.as_ref().map(ToString::to_string), Some("acme/2.0".to_string()));
            }
            Destination::File { .. } => panic!("expected a broker destination"),
        }
    }

    #[test]
    fn a_map_run_shaping_flag_reaches_the_manifest_output() {
        // `--writer-representation` shapes the run's output, so it must land on the built manifest.
        let args = map_args(&["cassiopeia", "map", "-i", "data.csv", "-m", "map.json5", "--writer-representation", "concise"]);

        let manifest = manifest_from_map_args(&args).unwrap();
        let representation = manifest.output().as_ref().and_then(|output: &ManifestOutput| *output.representation());

        assert!(representation.is_some());
    }

    /// Resolves the temporal representation a `map` command line records on its manifest output.
    fn map_temporal(command_line: &[&str]) -> Option<TemporalRepresentation> {
        let manifest = manifest_from_map_args(&map_args(command_line)).unwrap();
        manifest
            .output()
            .as_ref()
            .and_then(|output: &ManifestOutput| output.temporal().as_ref().map(ManifestTemporal::representation).copied())
    }

    #[test]
    fn a_series_representation_is_recorded_on_a_file_run() {
        let temporal = map_temporal(&[
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "file",
            "--output",
            "out",
            "--temporal-representation",
            "series",
        ]);

        assert_eq!(temporal, Some(TemporalRepresentation::Series));
    }

    #[test]
    fn a_series_representation_is_recorded_on_a_broker_run() {
        let temporal = map_temporal(&[
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "context-broker",
            "--broker-url",
            "http://localhost:9090/",
            "--temporal-representation",
            "series",
        ]);

        assert_eq!(temporal, Some(TemporalRepresentation::Series));
    }

    #[test]
    fn without_the_temporal_flag_the_manifest_output_leaves_it_unset() {
        let temporal = map_temporal(&["cassiopeia", "map", "-i", "data.csv", "-m", "map.json5", "--writer", "file", "--output", "out"]);

        assert_eq!(temporal, None);
    }

    #[test]
    fn a_temporal_representation_is_accepted_alongside_the_file_writer() {
        // `--temporal-representation` is a general output shape, not a broker-only flag, so it is valid
        // with a file writer.
        let result = Cli::try_parse_from([
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "file",
            "--output",
            "out",
            "--temporal-representation",
            "series",
        ]);

        assert!(result.is_ok());
    }

    /// Resolves the run-level failure policy a `map` command line records on its manifest.
    fn map_on_failure(command_line: &[&str]) -> Option<FailurePolicy> {
        *manifest_from_map_args(&map_args(command_line)).unwrap().on_failure()
    }

    #[test]
    fn a_continue_on_failure_flag_is_recorded_on_the_manifest() {
        let policy = map_on_failure(&["cassiopeia", "map", "-i", "data.csv", "-m", "map.json5", "--on-failure", "continue"]);

        assert_eq!(policy, Some(FailurePolicy::Continue));
    }

    #[test]
    fn an_ignore_on_failure_flag_is_recorded_on_the_manifest() {
        let policy = map_on_failure(&["cassiopeia", "map", "-i", "data.csv", "-m", "map.json5", "--on-failure", "ignore"]);

        assert_eq!(policy, Some(FailurePolicy::Ignore));
    }

    #[test]
    fn an_absent_on_failure_flag_leaves_the_manifest_policy_unset() {
        let policy = map_on_failure(&["cassiopeia", "map", "-i", "data.csv", "-m", "map.json5"]);

        assert_eq!(policy, None);
    }

    #[test]
    fn an_inline_var_flag_is_baked_into_the_manifest_global_vars() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--var",
            "valid_from=2026-08-04T16:00:00Z",
        ]);

        let manifest = manifest_from_map_args(&args).unwrap();

        let vars = manifest.vars().as_ref().unwrap();
        assert_eq!(vars.get("valid_from").and_then(|value| value.as_str()), Some("2026-08-04T16:00:00Z"));
    }

    #[test]
    fn no_var_flag_leaves_the_manifest_global_vars_unset() {
        let args = map_args(&["cassiopeia", "map", "-i", "data.csv", "-m", "map.json5"]);

        let manifest = manifest_from_map_args(&args).unwrap();

        assert_eq!(manifest.vars(), &None);
    }

    #[test]
    fn the_generate_command_bakes_the_on_failure_policy() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--on-failure",
            "ignore",
        ]);

        let manifest = manifest_from_gen_args(&args).unwrap();

        assert_eq!(*manifest.on_failure(), Some(FailurePolicy::Ignore));
    }

    #[test]
    fn the_generate_command_mirrors_the_temporal_representation() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "file",
            "--output",
            "out",
            "--temporal-representation",
            "series",
        ]);

        let output = build_gen_output(&args).unwrap();

        assert_eq!(
            output.temporal().as_ref().map(ManifestTemporal::representation),
            Some(&TemporalRepresentation::Series)
        );
    }

    /// The headers a destination sends to its broker, as lowercase name and value pairs.
    fn broker_header_pairs(destination: &Destination) -> Vec<(String, String)> {
        let Destination::ContextBroker { headers, .. } = destination else {
            panic!("expected a context-broker destination");
        };
        header_pairs(headers)
    }

    /// The headers of a set, as lowercase name and value pairs.
    fn header_pairs(headers: &RequestHeaders) -> Vec<(String, String)> {
        headers
            .iter()
            .map(|header| (header.name().to_string(), header.value().to_str().unwrap().to_owned()))
            .collect()
    }

    #[test]
    fn output_header_flags_become_the_broker_headers() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "context-broker",
            "--broker-url",
            "http://localhost:1026/",
            "--output-header",
            "Authorization: Bearer t",
            "--output-header",
            "X-Api-Key: k",
        ]);

        let destination = build_destination(&args.writer).unwrap();

        assert_eq!(
            broker_header_pairs(&destination),
            vec![("authorization".to_owned(), "Bearer t".to_owned()), ("x-api-key".to_owned(), "k".to_owned())]
        );
    }

    #[test]
    fn the_hidden_header_alias_still_sets_a_broker_header() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "context-broker",
            "--broker-url",
            "http://localhost:1026/",
            "--header",
            "Authorization: Bearer t",
        ]);

        let destination = build_destination(&args.writer).unwrap();

        assert_eq!(broker_header_pairs(&destination), vec![("authorization".to_owned(), "Bearer t".to_owned())]);
    }

    #[test]
    fn the_header_alias_is_hidden_from_the_help() {
        let help = Cli::try_parse_from(["cassiopeia", "map", "--help"]).unwrap_err().to_string();

        assert!(help.contains("--output-header"), "{help}");
        assert!(help.contains("--input-header"), "{help}");
        assert!(!help.contains("--header"), "{help}");
    }

    #[test]
    fn the_hidden_directory_alias_still_sets_the_generated_output_directory() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "file",
            "--directory",
            "out",
        ]);

        let output = build_gen_output(&args).unwrap();

        assert_eq!(output.destination(), &Destination::file(Some(PathBuf::from("out")), FileFraming::Array));
    }

    #[test]
    fn the_hidden_representation_alias_still_sets_the_generated_writer_representation() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--writer",
            "file",
            "--output",
            "out",
            "--representation",
            "concise",
        ]);

        let output = build_gen_output(&args).unwrap();

        assert_eq!(output.representation(), &Some(NgsiLdRepresentation::Concise));
    }

    #[test]
    fn the_representation_alias_belongs_to_the_generate_command_alone() {
        let result = Cli::try_parse_from([
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "-o",
            "out",
            "--representation",
            "concise",
        ]);

        assert!(result.is_err());
    }

    #[test]
    fn the_retired_generate_spellings_are_hidden_from_the_help() {
        let help = Cli::try_parse_from(["cassiopeia", "manifest", "generate", "--help"]).unwrap_err().to_string();

        assert!(help.contains("--output <DIRECTORY>"), "{help}");
        assert!(help.contains("--writer-representation"), "{help}");
        assert!(!help.contains("--directory"), "{help}");
        assert!(!help.contains(" --representation"), "{help}");
    }

    #[test]
    fn input_header_flags_become_the_remote_inputs_headers() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-i",
            "https://api.example/records",
            "-m",
            "map.json5",
            "--input-header",
            "Authorization: Apikey k",
            "--input-header",
            "X-Client-Name: c",
        ]);

        let manifest = manifest_from_map_args(&args).unwrap();

        let input = manifest.inputs().iter().next().unwrap();
        assert_eq!(
            header_pairs(input.headers()),
            vec![
                ("authorization".to_owned(), "Apikey k".to_owned()),
                ("x-client-name".to_owned(), "c".to_owned())
            ]
        );
    }

    #[test]
    fn input_headers_do_not_reach_the_broker() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-i",
            "https://api.example/records",
            "-m",
            "map.json5",
            "--writer",
            "context-broker",
            "--broker-url",
            "http://localhost:1026/",
            "--input-header",
            "X-Api-Key: k",
        ]);

        let destination = build_destination(&args.writer).unwrap();

        assert_eq!(broker_header_pairs(&destination), Vec::<(String, String)>::new());
    }

    #[test]
    fn an_input_header_on_a_local_input_is_refused() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--input-header",
            "X-Api-Key: secret-key",
        ]);

        let error = manifest_from_map_args(&args).unwrap_err();

        assert!(matches!(&error, Error::Manifest(ManifestError::HeadersOnLocalSource { path }) if path.as_path() == Path::new("data.csv")));
        assert!(!error.to_string().contains("secret-key"), "{error}");
    }

    /// The one input of the manifest `map` builds from `command_line`.
    fn map_input(command_line: &[&str]) -> ManifestInput {
        let manifest = manifest_from_map_args(&map_args(command_line)).unwrap();
        // The manifest is dropped here, so its input is cloned out of it.
        manifest.inputs().iter().next().unwrap().clone()
    }

    #[test]
    fn map_reads_a_broker_inline() {
        let input = map_input(&["cassiopeia", "map", "-t", "ngsi-v2", "-i", "https://h.example/v2", "-m", "m.json5", "-o", "out"]);

        assert_eq!(
            input.ngsi_v2(),
            Some(&NgsiV2Broker::new(
                ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap(),
                NgsiV2Settings::default()
            ))
        );
        assert_eq!(input.source().to_string(), "https://h.example/v2");
        assert_eq!(
            input.mapping_binding(),
            &MappingBinding::Single {
                mapping: PathBuf::from("m.json5")
            }
        );
    }

    #[test]
    fn map_reads_a_sensorthings_server_inline() {
        let input = map_input(&[
            "cassiopeia",
            "map",
            "-t",
            "sensorthings",
            "-i",
            "https://h.example/v1.1",
            "-m",
            "m.json5",
            "-o",
            "out",
        ]);

        assert_eq!(
            input.sensorthings(),
            Some(&SensorThingsService::new(
                ServiceRoot::try_from(Url::parse("https://h.example/v1.1").unwrap()).unwrap(),
                SensorThingsSettings::default()
            ))
        );
    }

    #[test]
    fn an_inline_broker_that_is_no_api_root_is_refused_as_a_manifest_is() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-t",
            "ngsi-v2",
            "-i",
            "https://h.example/orion",
            "-m",
            "m.json5",
            "-o",
            "out",
        ]);

        let error = manifest_from_map_args(&args).unwrap_err();

        assert!(matches!(&error, Error::Manifest(ManifestError::NotAnApiRoot { .. })), "{error:?}");
        assert_eq!(
            error.to_string(),
            "The NGSI-v2 input 'https://h.example/orion' is no API root: an NGSI-v2 API root ends in `/v2`, such as `https://orion.example.org/v2`"
        );
    }

    #[test]
    fn an_inline_tenancy_header_is_refused_naming_the_tenant_setting() {
        let args = map_args(&[
            "cassiopeia",
            "map",
            "-t",
            "ngsi-v2",
            "-i",
            "https://h.example/v2",
            "-m",
            "m.json5",
            "-o",
            "out",
            "--input-header",
            "Fiware-Service: a",
        ]);

        let error = manifest_from_map_args(&args).unwrap_err();

        assert!(matches!(&error, Error::Manifest(ManifestError::TenancyInHeaders { .. })), "{error:?}");
        assert!(error.to_string().contains("set 'tenant' there"), "{error}");
    }

    #[test]
    fn the_generate_command_writes_an_ngsi_v2_input_that_names_a_broker() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-t",
            "ngsi-v2",
            "-i",
            "https://orion.example.org/v2",
            "-m",
            "device.json5",
        ]);

        let manifest = manifest_from_gen_args(&args).unwrap();

        let input = manifest.inputs().iter().next().unwrap();
        assert_eq!(input.source().to_string(), "https://orion.example.org/v2");
        assert_eq!(input.format(), &Some(DataFormat::NgsiV2));
        assert!(!serde_json::to_string(input).unwrap().contains("ngsiV2"), "{input:?}");
    }

    #[test]
    fn the_generate_command_refuses_an_ngsi_v2_input_that_is_no_api_root() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-t",
            "ngsi-v2",
            "-i",
            "https://orion.example.org",
            "-m",
            "device.json5",
        ]);

        let error = manifest_from_gen_args(&args).unwrap_err();

        assert!(matches!(&error, Error::Manifest(ManifestError::NotAnApiRoot { .. })), "{error:?}");
    }

    #[test]
    fn the_generate_command_refuses_a_tenancy_header_on_an_ngsi_v2_input() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-t",
            "ngsi-v2",
            "-i",
            "https://orion.example.org/v2",
            "-m",
            "device.json5",
            "--input-header",
            "Fiware-Service: smartcity",
        ]);

        let error = manifest_from_gen_args(&args).unwrap_err();

        assert!(matches!(&error, Error::Manifest(ManifestError::TenancyInHeaders { .. })), "{error:?}");
    }

    #[test]
    fn an_inline_ngsi_v2_snapshot_names_the_format() {
        let args = map_args(&["cassiopeia", "map", "-t", "ngsi-v2", "-i", "madrid-air-current.jsonl", "-m", "device.json5"]);

        let manifest = manifest_from_map_args(&args).unwrap();

        let input = manifest.inputs().iter().next().unwrap();
        assert_eq!(input.format(), &Some(DataFormat::NgsiV2));
        assert_eq!(input.format().as_ref().map(ToString::to_string), Some("NGSI-v2".to_owned()));
    }

    #[test]
    fn an_input_header_conflicts_with_a_manifest() {
        let result = Cli::try_parse_from(["cassiopeia", "map", "--manifest", "run.json5", "--input-header", "X-Api-Key: k"]);

        assert!(result.is_err());
    }

    #[test]
    fn a_malformed_input_header_is_rejected_by_the_parser() {
        let result = Cli::try_parse_from([
            "cassiopeia",
            "map",
            "-i",
            "https://api.example/records",
            "-m",
            "map.json5",
            "--input-header",
            "no-colon",
        ]);

        assert!(result.is_err());
    }

    #[test]
    fn the_generate_command_records_the_input_headers() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-i",
            "https://api.example/records",
            "-m",
            "map.json5",
            "--input-header",
            "X-Api-Key: k",
        ]);

        let manifest = manifest_from_gen_args(&args).unwrap();

        let input = manifest.inputs().iter().next().unwrap();
        assert_eq!(header_pairs(input.headers()), vec![("x-api-key".to_owned(), "k".to_owned())]);
    }

    #[test]
    fn the_generate_command_refuses_an_input_header_on_a_local_input() {
        let args = gen_args(&[
            "cassiopeia",
            "manifest",
            "generate",
            "-i",
            "data.csv",
            "-m",
            "map.json5",
            "--input-header",
            "X-Api-Key: k",
        ]);

        assert!(matches!(
            manifest_from_gen_args(&args).unwrap_err(),
            Error::Manifest(ManifestError::HeadersOnLocalSource { .. })
        ));
    }
}
