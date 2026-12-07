use crate::cli::{input_read::InputHeaderArgs, ngsi_v2_cursor::NgsiV2CursorCommand};
use cassiopeia_ngsi_v2::{
    api_root::ApiRoot,
    tenancy::{
        service_path::{ServicePath, ServicePathError},
        tenant::{Tenant, TenantError},
    },
};
use clap::{Args, Parser, Subcommand};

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
    #[command(arg_required_else_help = true)]
    Types(TypesArgs),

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

    /// The tenant to list, sent as `Fiware-Service`, as the `tenant` setting of an `ngsi-v2` input
    /// names it; the broker's default tenant when absent.
    #[arg(long, value_name = "NAME", value_parser = tenant)]
    pub tenant: Option<Tenant>,

    /// A service path to list, sent in `Fiware-ServicePath`, as the `servicePaths` setting of an
    /// `ngsi-v2` input names it, such as `/Madrid/#`; repeat for up to ten. Every path when absent.
    #[arg(long = "service-path", value_name = "PATH", value_parser = service_path)]
    pub service_paths: Vec<ServicePath>,

    #[command(flatten)]
    pub headers: InputHeaderArgs,
}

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

#[cfg(test)]
mod tests {
    use crate::cli::{
        Cli,
        ngsi_v2::test_types_command::{command_line, types_args},
    };
    use cassiopeia_ngsi_v2::tenancy::{service_path::ServicePath, tenant::Tenant};
    use clap::Parser;
    use pretty_assertions::assert_eq;

    /// The message the command line `cassiopeia ngsi-v2 types` followed by `arguments` is refused
    /// with.
    fn refusal(arguments: &[&str]) -> String {
        Cli::try_parse_from(command_line(arguments)).unwrap_err().to_string()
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
        assert_eq!(args.tenant.as_ref().map(Tenant::as_str), Some("smartcity"));
        assert_eq!(args.service_paths.iter().map(ServicePath::as_str).collect::<Vec<_>>(), ["/Madrid/#", "/Lisbon"]);
        assert_eq!(args.headers.input_headers.len(), 1);
    }

    #[test]
    fn without_options_the_default_tenant_and_every_path_are_listed() {
        let args = types_args(&["https://h.example/v2"]);

        assert_eq!(args.tenant, None);
        assert_eq!(args.service_paths, Vec::new());
        assert_eq!(args.headers.input_headers, Vec::new());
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
}
