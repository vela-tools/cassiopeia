use crate::cli::validation_error::CliValidationError;
use cassiopeia_cli::migrate::{MigrationSource, MigrationTarget};
use cassiopeia_mapping_v4::migration::migration_style::MigrationStyle;
use clap::{ArgGroup, Args, Parser, Subcommand};
use std::path::PathBuf;

/// The `mapping` command group.
#[derive(Parser, Debug)]
pub struct MappingCommand {
    /// The mapping operation to perform.
    #[command(subcommand)]
    pub command: MappingSubcommand,
}

/// Operations over JSON5 mapping files.
#[derive(Subcommand, Debug)]
pub enum MappingSubcommand {
    /// Format a JSON5 mapping file.
    #[command(arg_required_else_help = true)]
    Format {
        /// The mapping file to format.
        mapping: PathBuf,

        /// Overwrite the file with the formatted content.
        #[arg(short, long, default_value_t = false)]
        replace: bool,
    },

    /// Convert a JSON5 mapping file to plain JSON.
    #[command(arg_required_else_help = true)]
    Convert {
        /// The JSON5 mapping file to convert.
        mapping: PathBuf,

        /// Output path for the converted file.
        #[arg(short, long)]
        output: PathBuf,
    },

    /// Migrate a mapping format v4 file, or every mapping a manifest references, to mapping format
    /// v5, reporting what is not converted exactly.
    #[command(arg_required_else_help = true)]
    Migrate(MigrateArgs),
}

/// Arguments for migrating mappings to mapping format v5.
#[derive(Args, Debug)]
#[command(group(ArgGroup::new("migrated").required(true).args(["mapping", "manifest"])))]
#[command(group(ArgGroup::new("in_place").args(["replace", "check"])))]
pub struct MigrateArgs {
    /// The mapping file to migrate.
    pub mapping: Option<PathBuf>,

    /// Migrate every mapping this manifest references; files already in v5 are left alone. Needs
    /// `--replace` or `--check`, since several mappings cannot be printed as one document.
    #[arg(long, value_name = "MANIFEST", requires = "in_place", conflicts_with = "output")]
    pub manifest: Option<PathBuf>,

    /// Write the v5 mapping to this new file instead of standard output.
    #[arg(short, long, value_name = "PATH", conflicts_with_all = ["replace", "check"])]
    pub output: Option<PathBuf>,

    /// Overwrite each mapping file with its v5 form.
    #[arg(short, long, default_value_t = false)]
    pub replace: bool,

    /// Apply every idiomatic alternative the report suggests, and list the output difference each
    /// causes.
    #[arg(long, default_value_t = false)]
    pub idiomatic: bool,

    /// Write nothing. Exit 0 when every mapping migrates exactly, 1 when the report lists a
    /// `changed` or an `applied` finding, 2 when the manifest or a mapping cannot be read.
    #[arg(long, default_value_t = false)]
    pub check: bool,
}

impl MigrateArgs {
    /// What the command migrates: the mapping, or the mappings of the manifest.
    ///
    /// # Errors
    /// Returns [`CliValidationError::MissingMigrationSource`] when neither is named, which clap
    /// refuses already.
    pub fn source(&self) -> Result<MigrationSource, CliValidationError> {
        match (&self.mapping, &self.manifest) {
            // The source owns its path, apart from the parsed arguments.
            (Some(mapping), _) => Ok(MigrationSource::Mapping(mapping.clone())),
            // The source owns its path, apart from the parsed arguments.
            (None, Some(manifest)) => Ok(MigrationSource::Manifest(manifest.clone())),
            (None, None) => Err(CliValidationError::MissingMigrationSource),
        }
    }

    /// How the command converts: with every idiomatic alternative applied when `--idiomatic` is
    /// given, and exactly otherwise.
    #[must_use]
    pub const fn style(&self) -> MigrationStyle {
        if self.idiomatic { MigrationStyle::Idiomatic } else { MigrationStyle::Exact }
    }

    /// Where the command writes what it migrates.
    #[must_use]
    pub fn target(&self) -> MigrationTarget {
        match (&self.output, self.replace, self.check) {
            (_, _, true) => MigrationTarget::Check,
            (_, true, false) => MigrationTarget::Replace,
            // The target owns its path, apart from the parsed arguments.
            (Some(output), false, false) => MigrationTarget::Output(output.clone()),
            (None, false, false) => MigrationTarget::Stdout,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::cli::{
        Cli,
        Commands,
        mapping::{MappingSubcommand, MigrateArgs},
    };
    use cassiopeia_cli::migrate::{MigrationSource, MigrationTarget};
    use cassiopeia_mapping_v4::migration::migration_style::MigrationStyle;
    use clap::Parser;
    use pretty_assertions::assert_eq;
    use std::path::PathBuf;

    /// The command line `cassiopeia mapping migrate <arguments>`, parsed.
    fn parsed_args(arguments: &[&str]) -> Result<MigrateArgs, clap::Error> {
        let command = ["cassiopeia", "mapping", "migrate"].iter().chain(arguments);
        let cli = Cli::try_parse_from(command)?;
        let Commands::Mapping(mapping) = cli.command else {
            panic!("a mapping command");
        };
        let MappingSubcommand::Migrate(args) = mapping.command else {
            panic!("a migrate command");
        };
        Ok(args)
    }

    /// What the command line `cassiopeia mapping migrate <arguments>` migrates, and where it writes.
    fn parsed(arguments: &[&str]) -> Result<(MigrationSource, MigrationTarget), clap::Error> {
        let args = parsed_args(arguments)?;
        Ok((args.source().unwrap(), args.target()))
    }

    #[test]
    fn a_mapping_or_a_manifest_with_where_to_write_is_parsed() {
        assert_eq!(
            parsed(&["m.json5"]).unwrap(),
            (MigrationSource::Mapping(PathBuf::from("m.json5")), MigrationTarget::Stdout)
        );
        assert_eq!(
            parsed(&["m.json5", "--output", "o.json5"]).unwrap(),
            (
                MigrationSource::Mapping(PathBuf::from("m.json5")),
                MigrationTarget::Output(PathBuf::from("o.json5"))
            )
        );
        assert_eq!(
            parsed(&["--manifest", "x", "--check"]).unwrap(),
            (MigrationSource::Manifest(PathBuf::from("x")), MigrationTarget::Check)
        );
        assert_eq!(
            parsed(&["--manifest", "x", "--replace", "--idiomatic"]).unwrap(),
            (MigrationSource::Manifest(PathBuf::from("x")), MigrationTarget::Replace)
        );
    }

    #[test]
    fn the_idiomatic_flag_selects_the_idiomatic_style_and_its_absence_the_exact_one() {
        assert_eq!(parsed_args(&["m.json5", "--idiomatic"]).unwrap().style(), MigrationStyle::Idiomatic);
        assert_eq!(parsed_args(&["m.json5"]).unwrap().style(), MigrationStyle::Exact);
    }

    #[test]
    fn a_manifest_without_replace_or_check_and_every_conflicting_pair_is_refused() {
        for arguments in [
            &["--manifest", "x"][..],
            &["m.json5", "--output", "o.json5", "--replace"],
            &["m.json5", "--manifest", "x", "--check"],
            &["--manifest", "x", "--output", "o.json5", "--check"],
            &["m.json5", "--check", "--replace"],
        ] {
            assert!(parsed(arguments).is_err(), "{arguments:?}");
        }
    }
}
