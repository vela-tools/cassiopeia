use crate::cli::{
    config::ConfigCommand,
    feedback::FeedbackCommand,
    manifest::ManifestCommand,
    map::MapArgs,
    mapping::MappingCommand,
    ngsi_v2::NgsiV2Command,
    schema::SchemaCommand,
    sdm::SdmCommand,
    sensorthings::SensorThingsCommand,
    version::{ABOUT, long_version, short_version},
};
use cassiopeia_cli::clap_theme::THEME;
use cassiopeia_diagnostic::verbosity::Verbosity;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

pub mod broker;
pub mod broker_option;
pub mod config;
pub mod context;
pub mod cursor_args;
pub mod failure;
pub mod feedback;
pub mod input_read;
pub mod manifest;
pub mod map;
pub mod mapping;
pub mod ngsi_v2;
pub mod ngsi_v2_cursor;
pub mod output_format;
pub mod sample_size;
pub mod scaffold_source;
pub mod schedule;
pub mod schema;
pub mod sdm;
pub mod sensorthings;
pub mod sensorthings_cursor;
pub mod validation_error;
pub mod validator;
pub mod version;
pub mod writer;

/// The Cassiopeia command-line interface: a data mapper that transforms source files into NGSI-LD
/// entities.
#[derive(Parser, Debug)]
#[command(version = short_version(), long_version = long_version(), about = ABOUT, long_about = None)]
#[command(arg_required_else_help = true)]
#[command(disable_help_subcommand = true)]
#[command(styles = THEME)]
pub struct Cli {
    /// Path to a configuration file.
    #[arg(long, short = 'c', global = true, value_name = "PATH")]
    pub config: Option<PathBuf>,

    /// Show the full detail of every reported problem.
    #[arg(long, short = 'v', global = true)]
    pub verbose: bool,

    /// The command to run.
    #[command(subcommand)]
    pub command: Commands,
}

impl Cli {
    /// How much of each diagnostic the run renders.
    ///
    /// The flag is turned into the domain value here, at the boundary, so no bare boolean travels
    /// any further into the program.
    #[must_use]
    pub const fn verbosity(&self) -> Verbosity {
        if self.verbose { Verbosity::Full } else { Verbosity::Concise }
    }
}

/// The top-level commands the CLI exposes.
#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Smart Data Models operations.
    #[command(arg_required_else_help = true)]
    Sdm(SdmCommand),

    /// Mapping file operations.
    #[command(arg_required_else_help = true)]
    Mapping(MappingCommand),

    /// JSON Schema operations.
    #[command(arg_required_else_help = true)]
    Schema(SchemaCommand),

    /// Manifest file operations.
    #[command(arg_required_else_help = true)]
    Manifest(Box<ManifestCommand>),

    /// Configuration file operations.
    #[command(arg_required_else_help = true)]
    Config(ConfigCommand),

    /// Map data to a Smart Data Model.
    #[command(arg_required_else_help = true)]
    Map(Box<MapArgs>),

    /// Browse a Smart Data Model schema tree in the terminal.
    Explorer {
        /// Use the light theme instead of the dark theme.
        #[arg(long, default_value_t = false)]
        light: bool,
    },

    /// Author a mapping against a schema in the terminal.
    Wizard {
        /// Use the light theme instead of the dark theme.
        #[arg(long, default_value_t = false)]
        light: bool,
    },

    /// Detect the source format of a data file.
    #[command(arg_required_else_help = true)]
    Profile {
        /// The file to profile.
        file: PathBuf,
    },

    /// SensorThings API server operations.
    #[command(name = "sensorthings", arg_required_else_help = true)]
    SensorThings(SensorThingsCommand),

    /// NGSI-v2 context broker operations.
    #[command(name = "ngsi-v2", arg_required_else_help = true)]
    NgsiV2(NgsiV2Command),

    /// Print a diagnostic report to attach when filing a bug.
    Bugreport,

    /// Turn the occasional feedback notice on or off, or show its status.
    #[command(arg_required_else_help = true)]
    Feedback(FeedbackCommand),

    /// Generate the command-line and diagnostic codes reference pages in the current folder.
    #[command(hide = true)]
    Markdown,
}

#[cfg(test)]
mod tests {
    use crate::cli::Cli;
    use cassiopeia_diagnostic::verbosity::Verbosity;
    use clap::Parser;
    use pretty_assertions::assert_eq;

    fn parsed(arguments: &[&str]) -> Cli {
        Cli::try_parse_from(arguments).expect("the arguments must parse")
    }

    #[test]
    fn a_run_without_the_flag_is_concise() {
        assert_eq!(parsed(&["cassiopeia", "bugreport"]).verbosity(), Verbosity::Concise);
    }

    #[test]
    fn the_short_flag_selects_the_full_detail() {
        assert_eq!(parsed(&["cassiopeia", "-v", "bugreport"]).verbosity(), Verbosity::Full);
    }

    #[test]
    fn the_long_flag_is_accepted_after_a_subcommand() {
        // The flag is global, so it is accepted wherever a reader would naturally type it.
        assert_eq!(parsed(&["cassiopeia", "bugreport", "--verbose"]).verbosity(), Verbosity::Full);
    }
}
