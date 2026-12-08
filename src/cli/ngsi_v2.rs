use crate::cli::{input_read::InputHeaderArgs, ngsi_v2_cursor::NgsiV2CursorCommand, sample_size::sample, scaffold_source::ScaffoldSource};
use cassiopeia_ngsi_v2::{
    api_root::ApiRoot,
    entity::entity_type::EntityType,
    settings::page_size::PageSize,
    tenancy::{
        service_path::{ServicePath, ServicePathError},
        tenant::{Tenant, TenantError},
    },
};
use clap::{
    Args,
    Parser,
    Subcommand,
    builder::{StringValueParser, TypedValueParser},
};
use std::path::PathBuf;

/// The `ngsi-v2` command group.
#[derive(Parser, Debug)]
pub struct NgsiV2Command {
    /// The NGSI-v2 operation to perform.
    #[command(subcommand)]
    pub command: NgsiV2Subcommand,
}

/// Operations on what Cassiopeia reads from NGSI-v2 context brokers.
#[derive(Subcommand, Debug)]
pub enum NgsiV2Subcommand {
    /// List the entity types an NGSI-v2 broker holds.
    ///
    /// Prints one row per entity type and attribute, sorted by type, then by attribute: the type, the
    /// number of its entities the broker counts in the tenant and the service paths asked for, the
    /// attribute, and every type the broker found for the attribute, in its order. A type without
    /// attributes is one row with `-` in the last two columns. The listing asks the broker's
    /// `/types` page by page, by offset, so a type created or removed while it is listed can be
    /// repeated or missed: it is a view of the broker, not a read of it.
    #[command(
        arg_required_else_help = true,
        mut_arg("input_headers", |arg| arg.help(BROKER_INPUT_HEADER_HELP))
    )]
    Types(TypesArgs),

    /// Write a first mapping per entity type from an NGSI-v2 broker or snapshot.
    ///
    /// From a broker, it lists the entity types as `ngsi-v2 types` does, then asks for up to
    /// `--sample` entities of each type written, the oldest, in one request per type: one listing and
    /// one request per type, and against a broker older than Orion 3.1.0, which refuses
    /// `options=skipForwarding`, a registrations check before and after each type's request. The
    /// listing gives the types, their attributes and the counts; the sample the metadata, the service
    /// paths and the shape of the values. From a snapshot, it reads every entity, one at a time.
    ///
    /// It writes one mapping in format v5 per entity type, `<DIRECTORY>/<type>.json5`, named after the
    /// NGSI-LD type the mapping writes and followed by `_2`, `_3` and so on where the list, or a
    /// mapping before it, has that file name compared without regard to case, and
    /// `<DIRECTORY>/mappings.json5`, a `mappings` list ready to paste into an `ngsi-v2` input, whose
    /// `collection` is each type as the broker serves it, and whose `mapping` names its file. Every
    /// request is made before any file is written, and a file already there is never overwritten: the
    /// command fails naming it before it writes anything. It prints one line for each thing it could
    /// not decide or had to change, naming the entity type and the attribute or metadata, and exits
    /// with success: such a line is a note for whoever reads the mappings, not an error. The mappings
    /// are a starting point a person reads before they run.
    #[command(
        arg_required_else_help = true,
        mut_arg("input_headers", |arg| arg.help(BROKER_INPUT_HEADER_HELP))
    )]
    Scaffold(ScaffoldArgs),

    /// Inspect and reset the cursors of incremental reads.
    #[command(arg_required_else_help = true)]
    Cursor(NgsiV2CursorCommand),
}

/// The arguments of `ngsi-v2 types`.
#[derive(Args, Debug)]
pub struct TypesArgs {
    /// The broker's API root, ending in `/v2`, such as `https://orion.example.org/v2`. It carries no
    /// credentials: send them with `--input-header`.
    #[arg(value_name = "API_ROOT")]
    pub root: ApiRoot,

    /// The tenant and the service paths listed, and the headers sent.
    #[command(flatten)]
    pub broker: BrokerReadArgs,
}

/// The arguments of `ngsi-v2 scaffold`.
#[derive(Args, Debug)]
pub struct ScaffoldArgs {
    /// The broker's API root, ending in `/v2`, such as `https://orion.example.org/v2`, or the path of a
    /// snapshot, as an `ngsi-v2` input's run writes one: an `http` or `https` URL is an API root, and
    /// anything else, a `file:` URL among them, a path.
    #[arg(value_name = "API_ROOT|SNAPSHOT")]
    pub source: ScaffoldSource,

    /// The folder the mappings and their list are written into, created when missing.
    #[arg(short, long, value_name = "DIRECTORY")]
    pub output: PathBuf,

    /// An entity type to write a mapping for, as the broker serves it, such as `Room-1`; repeat for
    /// several. Every type of the broker or the snapshot when absent. A type the broker does not list,
    /// or the snapshot holds no entity of, is refused.
    #[arg(long = "type", value_name = "TYPE", value_parser = StringValueParser::new().map(EntityType::from))]
    pub types: Vec<EntityType>,

    /// The most entities of each type asked for from a broker, 1 to 1000; 100 when absent. The oldest
    /// are asked for, in one request per type. Refused with a snapshot.
    #[arg(long, value_name = "COUNT", value_parser = sample)]
    pub sample: Option<PageSize>,

    /// Read every value that was text through `percent_decode`: the value of a Property, a
    /// sub-attribute's value and a `unitCode`. For a broker whose producers percent-encode the
    /// characters Orion refuses in a value.
    #[arg(long)]
    pub percent_decode: bool,

    /// The tenant and the service paths read from a broker, and the headers sent; each refused with a
    /// snapshot.
    #[command(flatten)]
    pub broker: BrokerReadArgs,
}

/// What a command that reads a broker itself reads, and sends with every request.
///
/// Shared by `ngsi-v2 types` and `ngsi-v2 scaffold`, so their tenancy flags cannot drift apart.
#[derive(Args, Debug)]
pub struct BrokerReadArgs {
    /// The tenant read, sent as `Fiware-Service`, as the `tenant` setting of an `ngsi-v2` input names
    /// it; the broker's default tenant when absent.
    #[arg(long, value_name = "NAME", value_parser = tenant)]
    pub tenant: Option<Tenant>,

    /// A service path read, sent in `Fiware-ServicePath`, as the `servicePaths` setting of an
    /// `ngsi-v2` input names it, such as `/Madrid/#`; repeat for up to ten. Every path when absent.
    #[arg(long = "service-path", value_name = "PATH", value_parser = service_path)]
    pub service_paths: Vec<ServicePath>,

    /// The headers sent with every request, beside the tenancy headers of `--tenant` and
    /// `--service-path`.
    #[command(flatten)]
    pub headers: InputHeaderArgs,
}

/// The help of `--input-header` for the commands that read a broker themselves, which read no input
/// of a run and refuse the headers their own flags send.
const BROKER_INPUT_HEADER_HELP: &str = "Extra HTTP header sent with every request, written as `Name: Value`; repeat for several. Typically carries a token, e.g. `--input-header \"X-Auth-Token: <token>\"`. `Fiware-Service` and `Fiware-ServicePath` are refused: give them with `--tenant` and `--service-path`";

/// Reads a `--tenant`, checked as the `tenant` setting is.
fn tenant(text: &str) -> Result<Tenant, TenantError> {
    Tenant::try_from(text.to_owned())
}

/// Reads a `--service-path`, checked as each of the `servicePaths` setting is.
fn service_path(text: &str) -> Result<ServicePath, ServicePathError> {
    ServicePath::try_from(text.to_owned())
}

/// What the tests of `ngsi-v2 types` share: its command line, parsed.
#[cfg(test)]
pub(crate) mod test_types_command {
    use crate::cli::{
        Cli,
        Commands,
        ngsi_v2::{NgsiV2Subcommand, TypesArgs},
    };
    use clap::Parser;

    /// The command line `cassiopeia ngsi-v2 types` followed by `arguments`.
    pub(crate) fn command_line<'a>(arguments: &[&'a str]) -> Vec<&'a str> {
        [&["cassiopeia", "ngsi-v2", "types"], arguments].concat()
    }

    /// The arguments of the command line `cassiopeia ngsi-v2 types` followed by `arguments`, which
    /// clap accepts.
    pub(crate) fn types_args(arguments: &[&str]) -> TypesArgs {
        let Commands::NgsiV2(command) = Cli::try_parse_from(command_line(arguments)).unwrap().command else {
            panic!("expected the ngsi-v2 command");
        };
        let NgsiV2Subcommand::Types(args) = command.command else {
            panic!("expected the types command");
        };
        args
    }
}

/// What the tests of `ngsi-v2 scaffold` share: its command line, parsed.
#[cfg(test)]
pub(crate) mod test_scaffold_command {
    use crate::cli::{
        Cli,
        Commands,
        ngsi_v2::{NgsiV2Subcommand, ScaffoldArgs},
    };
    use clap::Parser;

    /// The command line `cassiopeia ngsi-v2 scaffold` followed by `arguments`.
    pub(crate) fn scaffold_command_line<'a>(arguments: &[&'a str]) -> Vec<&'a str> {
        [&["cassiopeia", "ngsi-v2", "scaffold"], arguments].concat()
    }

    /// The arguments of the command line `cassiopeia ngsi-v2 scaffold` followed by `arguments`,
    /// which clap accepts.
    pub(crate) fn scaffold_args(arguments: &[&str]) -> ScaffoldArgs {
        let Commands::NgsiV2(command) = Cli::try_parse_from(scaffold_command_line(arguments)).unwrap().command else {
            panic!("expected the ngsi-v2 command");
        };
        let NgsiV2Subcommand::Scaffold(args) = command.command else {
            panic!("expected the scaffold command");
        };
        args
    }
}

#[cfg(test)]
mod tests {
    use crate::cli::{
        Cli,
        ngsi_v2::{
            BROKER_INPUT_HEADER_HELP,
            test_scaffold_command::{scaffold_args, scaffold_command_line},
            test_types_command::{command_line, types_args},
        },
        scaffold_source::ScaffoldSource,
    };
    use cassiopeia_ngsi_v2::{
        entity::entity_type::EntityType,
        settings::page_size::PageSize,
        tenancy::{service_path::ServicePath, tenant::Tenant},
    };
    use clap::{CommandFactory, Parser};
    use pretty_assertions::assert_eq;
    use std::path::PathBuf;

    /// The message the command line `cassiopeia ngsi-v2 types` followed by `arguments` is refused
    /// with.
    fn refusal(arguments: &[&str]) -> String {
        Cli::try_parse_from(command_line(arguments)).unwrap_err().to_string()
    }

    /// The message the command line `cassiopeia ngsi-v2 scaffold` followed by `arguments` is refused
    /// with.
    fn scaffold_refusal(arguments: &[&str]) -> String {
        Cli::try_parse_from(scaffold_command_line(arguments)).unwrap_err().to_string()
    }

    #[test]
    fn the_types_command_reads_its_root_tenant_paths_and_headers() {
        let args = types_args(&[
            "https://orion.example.org/v2/",
            "--tenant",
            "smartcity",
            "--service-path",
            "/Madrid/#",
            "--service-path",
            "/Lisbon",
            "--input-header",
            "X-Auth-Token: t",
        ]);

        assert_eq!(args.root.to_string(), "https://orion.example.org/v2");
        assert_eq!(args.broker.tenant.as_ref().map(Tenant::as_str), Some("smartcity"));
        assert_eq!(
            args.broker.service_paths.iter().map(ServicePath::as_str).collect::<Vec<_>>(),
            ["/Madrid/#", "/Lisbon"]
        );
        assert_eq!(args.broker.headers.input_headers.len(), 1);
    }

    #[test]
    fn without_options_the_default_tenant_and_every_path_are_listed() {
        let args = types_args(&["https://h.example/v2"]);

        assert_eq!(args.broker.tenant, None);
        assert_eq!(args.broker.service_paths, Vec::new());
        assert_eq!(args.broker.headers.input_headers, Vec::new());
    }

    #[test]
    fn types_refuses_a_source_that_is_no_api_root() {
        let error = refusal(&["https://h.example/orion"]);

        assert!(
            error.contains("an NGSI-v2 API root ends in `/v2`, such as `https://orion.example.org/v2`"),
            "{error}"
        );
    }

    #[test]
    fn a_malformed_tenant_or_service_path_is_refused_with_the_manifest_s_message() {
        for (arguments, why) in [
            (
                ["https://h.example/v2", "--tenant", "smart-city"],
                "the tenant 'smart-city' holds '-', but a tenant holds only lowercase ASCII letters, digits and `_`",
            ),
            (
                ["https://h.example/v2", "--service-path", "Madrid"],
                "the service path 'Madrid' does not start with `/`, though a service path is absolute",
            ),
        ] {
            let error = refusal(&arguments);

            assert!(error.contains(why), "{arguments:?}: {error}");
        }
    }

    #[test]
    fn the_input_header_of_the_broker_commands_has_help_of_its_own() {
        let command = Cli::command();
        for name in ["types", "scaffold"] {
            let subcommand = command.find_subcommand("ngsi-v2").and_then(|group| group.find_subcommand(name)).unwrap();
            let header = subcommand.get_arguments().find(|argument| argument.get_id() == "input_headers").unwrap();

            assert_eq!(header.get_help().map(ToString::to_string), Some(BROKER_INPUT_HEADER_HELP.to_owned()), "{name}");
        }
    }

    #[test]
    fn the_scaffold_command_reads_its_snapshot_folder_types_and_flag() {
        let args = scaffold_args(&[
            "madrid-air-current.jsonl",
            "--output",
            "out",
            "--type",
            "Device",
            "--type",
            "Room-1",
            "--percent-decode",
        ]);

        assert_eq!(args.source, ScaffoldSource::Snapshot(PathBuf::from("madrid-air-current.jsonl")));
        assert_eq!(args.output, PathBuf::from("out"));
        assert_eq!(args.types.iter().map(EntityType::as_str).collect::<Vec<_>>(), ["Device", "Room-1"]);
        assert!(args.percent_decode);
    }

    #[test]
    fn the_scaffold_command_reads_a_broker_with_its_tenancy_headers_and_sample() {
        let args = scaffold_args(&[
            "https://orion.example.org/v2",
            "-o",
            "out",
            "--tenant",
            "smartcity",
            "--service-path",
            "/Madrid/#",
            "--input-header",
            "X-Auth-Token: t",
            "--sample",
            "2",
        ]);

        let ScaffoldSource::Broker(root) = &args.source else {
            panic!("expected a broker");
        };
        assert_eq!(root.to_string(), "https://orion.example.org/v2");
        assert_eq!(args.broker.tenant.as_ref().map(Tenant::as_str), Some("smartcity"));
        assert_eq!(args.broker.service_paths.iter().map(ServicePath::as_str).collect::<Vec<_>>(), ["/Madrid/#"]);
        assert_eq!(args.broker.headers.input_headers.len(), 1);
        assert_eq!(args.sample.map(PageSize::get), Some(2));
    }

    #[test]
    fn without_options_every_type_is_scaffolded_as_served() {
        let args = scaffold_args(&["madrid-air-current.jsonl", "-o", "out"]);

        assert_eq!(args.types, Vec::new());
        assert_eq!(args.sample, None);
        assert!(!args.percent_decode);
    }

    #[test]
    fn a_sample_outside_one_to_a_thousand_is_refused_naming_the_range() {
        for count in ["0", "1001", "ten"] {
            let error = scaffold_refusal(&["https://h.example/v2", "-o", "out", "--sample", count]);

            assert!(
                error.contains(&format!(
                    "invalid value '{count}' for '--sample <COUNT>': a sample is 1 to 1000 entities of each type"
                )),
                "{count}: {error}"
            );
        }
    }

    #[test]
    fn scaffold_refuses_a_url_that_is_no_api_root() {
        let error = scaffold_refusal(&["https://h.example/orion", "-o", "out"]);

        assert!(
            error.contains("an NGSI-v2 API root ends in `/v2`, such as `https://orion.example.org/v2`"),
            "{error}"
        );
    }

    #[test]
    fn scaffold_requires_an_output_folder() {
        let error = Cli::try_parse_from(scaffold_command_line(&["madrid-air-current.jsonl"]))
            .unwrap_err()
            .to_string();

        assert!(error.contains("--output <DIRECTORY>"), "{error}");
    }
}
