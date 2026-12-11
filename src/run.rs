use crate::{
    bug_report,
    cli::{
        Cli,
        Commands,
        config::ConfigSubcommand,
        feedback::FeedbackSubcommand,
        manifest::ManifestSubcommand,
        mapping::MappingSubcommand,
        ngsi_v2::NgsiV2Subcommand,
        ngsi_v2_cursor::NgsiV2CursorSubcommand,
        schema::SchemaSubcommand,
        sdm::SdmSubcommand,
        sensorthings::SensorThingsSubcommand,
        sensorthings_cursor::CursorSubcommand,
    },
    config_overrides::overrides_from_cli,
    error::{Error, Result},
    manifest_build::manifest_from_gen_args,
    ngsi_v2_scaffold_setup::scaffold_mappings,
    ngsi_v2_types_setup::list_broker_types,
    notice_eligibility::{NoticeEligibility, notice_eligibility},
    pipeline_setup::run_mapping,
    readings_setup::list_server_readings,
    reporter_setup::init_terminal_reporter,
    shutdown::{self, stop_signal},
    worker_threads::worker_thread_count,
};
use cassiopeia_cli::{
    config::CliConfig,
    config_scaffold,
    convert,
    cursors_table::{render_cursor_list, render_cursor_positions},
    dereference,
    explorer,
    feedback::{current_feedback_status, set_feedback_preference},
    feedback_notice::offer_feedback_notice,
    feedback_status_report::render_feedback_status,
    format::{self, FormatOutcome},
    markdown,
    migrate::{MigrationTarget, migrate_mappings},
    migration_report::render_migration_report,
    ngsi_v2_cursors::{list_ngsi_v2_cursors, reset_ngsi_v2_cursor, show_ngsi_v2_cursor},
    ngsi_v2_cursors_table::{render_ngsi_v2_cursor, render_ngsi_v2_cursor_list},
    ngsi_v2_types_table::render_types,
    outcome_report::{Outcome, render_outcome},
    profiler,
    readings_table::{render_limit_note, render_readings},
    schema_listing::{ListingSource, render_schema_listing},
    sdm,
    sensorthings_cursors::{list_cursors, reset_cursor, show_cursor},
    theme_choice::ThemeChoice,
    wizard,
};
use cassiopeia_configuration::{config::Config, loader::ConfigLoader};
use cassiopeia_diagnostic::verbosity::Verbosity;
use cassiopeia_directories::locations::{config_file, feedback_state_file};
use cassiopeia_feedback_notice::preference::Preference;
use cassiopeia_ngsi_v2_scaffold::type_notes::TypeNotes;
use cassiopeia_reporter::reporter::Reporter;
use cassiopeia_terminal_style::{
    control_character::escape_control_characters,
    rendering::{Stream, detect_rendering},
};
use clap::Parser;
use rayon::ThreadPoolBuilder;
use std::{borrow::Cow, fs::metadata, path::Path, process::ExitCode};

/// The pipeline worker threads run deep NGSI-LD resolution recursively, so they need a larger stack
/// than the rayon default.
const WORKER_STACK_SIZE: usize = 8 * 1024 * 1024;

/// Parses the command line, loads configuration, initializes reporting, and dispatches the command,
/// giving the exit status it completes with.
///
/// A command that may end with a feedback notice, and that succeeded with no stop signal cutting it
/// short, offers one after its own output.
pub fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let config = load_config(&cli)?;

    let reporter = init_terminal_reporter(&config.logger, cli.verbosity())?;
    build_thread_pool(&config)?;

    let cli_config = CliConfig {
        schemas_folder: &config.schemas.folder,
        mappings_folder: &config.mappings.folder,
        download: &config.download,
    };

    let code = dispatch(&cli.command, &config, &cli_config, reporter, cli.verbosity())?;
    if notice_eligibility(&cli.command, code, stop_signal()) == NoticeEligibility::Eligible {
        offer_feedback_notice(&feedback_state_file());
    }
    Ok(code)
}

/// Loads the configuration, layering the file and the command's CLI overrides.
///
/// Precedence for the file: an explicit `--config` path is honoured verbatim and, being named, is
/// an error when it does not exist. With none given, `config.toml` is auto-discovered in the XDG
/// config directory (or the container config root); its absence is not an error, so it is layered
/// only when it actually exists; otherwise the built-in defaults and the environment stand alone.
fn load_config(cli: &Cli) -> Result<Config> {
    let mut loader = ConfigLoader::new();
    if let Some(path) = &cli.config {
        loader = loader.with_file(path);
    } else {
        let discovered = config_file();
        if discovered.exists() {
            loader = loader.with_file(discovered);
        }
    }
    for config_override in overrides_from_cli(&cli.command) {
        loader = loader.with_override(config_override);
    }

    Ok(loader.load()?)
}

/// Installs the global rayon thread pool the batch pipeline stages run on.
///
/// The pool is sized before any stage starts, so its width is a property of the whole run rather
/// than something an individual stage negotiates.
fn build_thread_pool(config: &Config) -> Result<()> {
    ThreadPoolBuilder::new()
        .num_threads(worker_thread_count(config.pipeline.worker_threads))
        .stack_size(WORKER_STACK_SIZE)
        .build_global()
        .map_err(|source| Error::ThreadPool { source })
}

/// Dispatches a parsed command to its handler.
///
/// One-shot commands do their work and render a structured completion report at this boundary (the
/// human-facing confirmation to stderr, the machine-consumable listing to stdout), so the handlers
/// themselves stay free of presentation. Only the streaming commands (`map`, `sdm download`) still
/// thread the live reporter; a report that renders a problem's causes renders as many as `verbosity`
/// shows of a reported one.
fn dispatch(command: &Commands, config: &Config, cli_config: &CliConfig<'_>, reporter: &'static dyn Reporter, verbosity: Verbosity) -> Result<ExitCode> {
    match command {
        Commands::Sdm(command) => dispatch_sdm(&command.command, cli_config, reporter).map(|()| ExitCode::SUCCESS),
        Commands::Mapping(command) => dispatch_mapping(&command.command, verbosity),
        Commands::Schema(command) => dispatch_schema(&command.command).map(|()| ExitCode::SUCCESS),
        Commands::Manifest(command) => dispatch_manifest(&command.command).map(|()| ExitCode::SUCCESS),
        Commands::Config(command) => dispatch_config(&command.command).map(|()| ExitCode::SUCCESS),
        Commands::Map(args) => run_mapping(args, config, reporter, shutdown::watch_stop_signals()?).map(|()| ExitCode::SUCCESS),
        Commands::Explorer { light } => {
            explorer::launch_explorer(cli_config, ThemeChoice::from_light(*light))?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Wizard { light } => {
            wizard::launch_wizard(cli_config, ThemeChoice::from_light(*light))?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Profile { file } => {
            profiler::profile_file(file)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::SensorThings(command) => dispatch_sensorthings(&command.command, &config.cursors.folder).map(|()| ExitCode::SUCCESS),
        Commands::NgsiV2(command) => dispatch_ngsi_v2(&command.command, &config.cursors.folder, cli_config.schemas_folder).map(|()| ExitCode::SUCCESS),
        Commands::Bugreport => {
            bug_report::print_report();
            Ok(ExitCode::SUCCESS)
        }
        Commands::Feedback(command) => dispatch_feedback(&command.command).map(|()| ExitCode::SUCCESS),
        Commands::Markdown => {
            let commands = markdown::write_command_reference::<Cli>(Path::new("cli.md"))?;
            report_outcome(&Outcome::CommandReferenceWritten {
                size: written_size(&commands),
                path: commands,
            });
            let codes = markdown::write_diagnostic_codes_reference(Path::new("diagnostic-codes.md"))?;
            report_outcome(&Outcome::DiagnosticCodesReferenceWritten {
                size: written_size(&codes),
                path: codes,
            });
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// Renders a completed one-shot command's outcome to stderr, coloured only for an interactive
/// terminal, so a redirected or piped invocation keeps stderr plain.
fn report_outcome(outcome: &Outcome) {
    eprintln!("{}", render_outcome(outcome, detect_rendering(Stream::Stderr)));
}

/// The byte size of a file that was just written, or zero when it cannot be stat-ed: a fallback for
/// the effectively-impossible case of a file becoming unreadable between the write and this call.
fn written_size(path: &Path) -> u64 {
    metadata(path).map_or_default(|meta| meta.len())
}

/// Dispatches an `sdm` subcommand. `download` streams progress through the reporter; `list` and
/// `search` write their names to stdout so a pipe (`cass sdm list | grep …`) sees them.
fn dispatch_sdm(command: &SdmSubcommand, cli_config: &CliConfig<'_>, reporter: &'static dyn Reporter) -> Result<()> {
    match command {
        SdmSubcommand::Download => {
            sdm::download_schemas(cli_config, reporter)?;
        }
        SdmSubcommand::List => {
            let names = sdm::list_schemas(cli_config)?;
            println!("{}", render_schema_listing(ListingSource::All, &names, detect_rendering(Stream::Stdout)));
        }
        SdmSubcommand::Search { query } => {
            let names = sdm::search_schemas(cli_config, query)?;
            println!(
                "{}",
                render_schema_listing(ListingSource::Query(query), &names, detect_rendering(Stream::Stdout))
            );
        }
    }
    Ok(())
}

/// Dispatches a `sensorthings` subcommand, the `cursor` ones over the cursors folder `cursors`.
/// `readings` writes its table to stdout, so a pipe sees it, and a note on a read a limit cut short
/// to stderr.
fn dispatch_sensorthings(command: &SensorThingsSubcommand, cursors: &Path) -> Result<()> {
    match command {
        SensorThingsSubcommand::Readings(args) => {
            let listing = list_server_readings(args, shutdown::watch_stop_signals()?)?;
            println!("{}", render_readings(listing.readings()));
            for limit in listing.limits_reached() {
                eprintln!("{}", render_limit_note(limit));
            }
        }
        SensorThingsSubcommand::Cursor(command) => dispatch_cursor(&command.command, cursors)?,
    }
    Ok(())
}

/// Dispatches a `sensorthings cursor` subcommand over the cursors folder `cursors`, the one runs keep
/// their cursors in. `list` and `show` write their tables to stdout, so a pipe sees them, and `reset`
/// reports the store it changed.
fn dispatch_cursor(command: &CursorSubcommand, cursors: &Path) -> Result<()> {
    match command {
        CursorSubcommand::List => println!("{}", render_cursor_list(&list_cursors(cursors)?)),
        CursorSubcommand::Show(args) => println!("{}", render_cursor_positions(&show_cursor(cursors, &args.cursor)?)),
        CursorSubcommand::Reset(args) => {
            let store = reset_cursor(cursors, &args.reset.cursor.cursor, &args.scope(), args.reset.to)?;
            report_outcome(&Outcome::CursorReset { store });
        }
    }
    Ok(())
}

/// Dispatches an `ngsi-v2` subcommand, the `cursor` ones over the cursors folder `cursors`, and
/// `scaffold` with the Smart Data Models catalog kept in `schemas`. `types` writes its table to
/// stdout, so a pipe sees it, and `scaffold` its notes, one per line, and reports the list it wrote.
/// A note names a type as the broker served it, so it is printed with its control characters escaped.
fn dispatch_ngsi_v2(command: &NgsiV2Subcommand, cursors: &Path, schemas: &Path) -> Result<()> {
    match command {
        NgsiV2Subcommand::Types(args) => {
            println!("{}", render_types(&list_broker_types(args, shutdown::watch_stop_signals()?)?));
            Ok(())
        }
        NgsiV2Subcommand::Scaffold(args) => {
            let outcome = scaffold_mappings(args, schemas, shutdown::watch_stop_signals)?;
            for line in outcome.notes.iter().flat_map(TypeNotes::lines) {
                println!("{}", escape_control_characters(&line.to_string()));
            }
            report_outcome(&Outcome::MappingsScaffolded { list: outcome.list });
            Ok(())
        }
        NgsiV2Subcommand::Cursor(command) => dispatch_ngsi_v2_cursor(&command.command, cursors),
    }
}

/// Dispatches an `ngsi-v2 cursor` subcommand over the cursors folder `cursors`, the one runs keep
/// their cursors in. `list` and `show` write what they read to stdout, so a pipe sees it, and `reset`
/// reports the store it changed.
fn dispatch_ngsi_v2_cursor(command: &NgsiV2CursorSubcommand, cursors: &Path) -> Result<()> {
    match command {
        NgsiV2CursorSubcommand::List => println!("{}", render_ngsi_v2_cursor_list(&list_ngsi_v2_cursors(cursors)?)),
        NgsiV2CursorSubcommand::Show(args) => println!("{}", render_ngsi_v2_cursor(&show_ngsi_v2_cursor(cursors, &args.cursor)?)),
        NgsiV2CursorSubcommand::Reset(args) => {
            let store = reset_ngsi_v2_cursor(cursors, &args.cursor.cursor, args.to)?;
            report_outcome(&Outcome::CursorReset { store });
        }
    }
    Ok(())
}

/// Dispatches a `mapping` subcommand. `migrate` prints the v5 text to stdout when it writes no
/// file, and its report to stderr, naming why a mapping cannot be migrated as fully as `verbosity`
/// says; under `--check` it exits with its verdict.
fn dispatch_mapping(command: &MappingSubcommand, verbosity: Verbosity) -> Result<ExitCode> {
    match command {
        MappingSubcommand::Format { mapping, replace } => {
            match format::format_mapping(mapping, *replace)? {
                FormatOutcome::InPlace(path) => report_outcome(&Outcome::MappingFormatted { path }),
                // The formatted JSON5 already went to stdout; it is the result, and needs no report.
                FormatOutcome::ToStdout => {}
            }
            Ok(ExitCode::SUCCESS)
        }
        MappingSubcommand::Convert { mapping, output } => {
            let path = convert::convert_mapping(mapping, output)?;
            report_outcome(&Outcome::MappingConverted {
                size: written_size(&path),
                path,
            });
            Ok(ExitCode::SUCCESS)
        }
        MappingSubcommand::Migrate(args) => {
            let target = args.target();
            let run = migrate_mappings(&args.source()?, &target, args.style())?;
            if target == MigrationTarget::Stdout
                && let Some(text) = run.printed_text()
            {
                print!("{text}");
            }
            eprintln!("{}", render_migration_report(run.files(), verbosity, detect_rendering(Stream::Stderr)));
            Ok(match target {
                MigrationTarget::Check => run.verdict().exit_code(),
                MigrationTarget::Stdout | MigrationTarget::Output(_) | MigrationTarget::Replace => ExitCode::SUCCESS,
            })
        }
    }
}

/// Dispatches a `feedback` subcommand over the state file feedback notices keep. `on` and `off`
/// report the file they changed, and whether it was a damaged one they replaced, and `status`
/// writes its report to stdout, so a pipe sees it.
fn dispatch_feedback(command: &FeedbackSubcommand) -> Result<()> {
    let state = feedback_state_file();
    match command {
        FeedbackSubcommand::On => {
            let prior = set_feedback_preference(&state, Preference::Enabled)?;
            report_outcome(&Outcome::FeedbackNoticesTurnedOn { state, prior });
        }
        FeedbackSubcommand::Off => {
            let prior = set_feedback_preference(&state, Preference::Disabled)?;
            report_outcome(&Outcome::FeedbackNoticesTurnedOff { state, prior });
        }
        FeedbackSubcommand::Status => {
            let status = current_feedback_status(&state)?;
            println!("{}", render_feedback_status(&status, &state, detect_rendering(Stream::Stdout)));
        }
    }
    Ok(())
}

/// Dispatches a `schema` subcommand.
fn dispatch_schema(command: &SchemaSubcommand) -> Result<()> {
    match command {
        SchemaSubcommand::Dereference { schema } => {
            dereference::dereference_schema(schema)?;
            // The dereferenced payload is already on stdout; the outcome owns its path, so the
            // borrowed argument is cloned once for the terminal-final confirmation.
            report_outcome(&Outcome::SchemaDereferenced { schema: schema.clone() });
            Ok(())
        }
    }
}

/// Dispatches a `config` subcommand.
fn dispatch_config(command: &ConfigSubcommand) -> Result<()> {
    match command {
        ConfigSubcommand::Generate(args) => {
            let output = args.output.as_deref().map_or_else(|| Cow::Owned(config_file()), Cow::Borrowed);
            let path = config_scaffold::write_default_config(&output, args.overwrite())?;
            report_outcome(&Outcome::ConfigurationWritten {
                size: written_size(&path),
                path,
            });
            Ok(())
        }
    }
}

/// Dispatches a `manifest` subcommand.
fn dispatch_manifest(command: &ManifestSubcommand) -> Result<()> {
    match command {
        ManifestSubcommand::Generate(args) => {
            let manifest = manifest_from_gen_args(args)?;
            manifest.write_to_file(&args.manifest_output)?;
            // The outcome owns its path; the write borrows it, so it is cloned once for the report.
            report_outcome(&Outcome::ManifestWritten {
                size: written_size(&args.manifest_output),
                path: args.manifest_output.clone(),
            });
            Ok(())
        }
    }
}
