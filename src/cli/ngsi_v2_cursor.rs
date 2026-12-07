use crate::cli::cursor_args::{CursorArg, CursorResetArgs};
use clap::{Parser, Subcommand};

/// The `ngsi-v2 cursor` command group.
#[derive(Parser, Debug)]
pub struct NgsiV2CursorCommand {
    /// The cursor operation to perform.
    #[command(subcommand)]
    pub command: NgsiV2CursorSubcommand,
}

/// Operations on the cursors that keep how far incremental NGSI-v2 reads have read, in the cursors
/// folder of the `cursors.folder` setting, where runs keep them.
#[derive(Subcommand, Debug)]
pub enum NgsiV2CursorSubcommand {
    /// List the NGSI-v2 cursors in the cursors folder.
    ///
    /// Prints one row per cursor: its name, the API root and the tenant its position was read from,
    /// `-` for the default tenant, its high-water mark, `-` for a cursor without a position, and the
    /// number of entities it holds as seen. A cursor of another kind of input is left out.
    List,

    /// Show the broker, the selection and the position a cursor keeps.
    ///
    /// Prints one line each for the API root, the tenant, the selection the cursor recorded, its
    /// high-water mark and the number of entities it holds as seen; `-` for the default tenant, for
    /// a selection not recorded yet and for a cursor without a position.
    #[command(arg_required_else_help = true)]
    Show(CursorArg),

    /// Reset a cursor, so the next cycle reads the broker again from a chosen point.
    ///
    /// Without `--to`, removes the position, so the next cycle starts at the input's `initial`
    /// point, or reads every selected entity when it has none. With `--to`, sets the high-water mark
    /// to the target and forgets the entities seen, so the next cycle reads from the target minus the
    /// lookback. The cursor keeps its API root, its tenant and the selection it recorded, so an input
    /// whose selection differs from that one still starts the read again.
    #[command(arg_required_else_help = true)]
    Reset(CursorResetArgs),
}

#[cfg(test)]
mod tests {
    use crate::cli::{Cli, Commands, cursor_args::CursorResetArgs, ngsi_v2::NgsiV2Subcommand, ngsi_v2_cursor::NgsiV2CursorSubcommand};
    use cassiopeia_time_point::time_point::TimePoint;
    use clap::Parser;
    use pretty_assertions::assert_eq;
    use std::time::Duration;

    /// The command line `cassiopeia ngsi-v2 cursor` followed by `arguments`.
    fn command_line<'argument>(arguments: &'argument [&'argument str]) -> impl Iterator<Item = &'argument str> {
        ["cassiopeia", "ngsi-v2", "cursor"].into_iter().chain(arguments.iter().copied())
    }

    /// The `ngsi-v2 cursor` subcommand of `cassiopeia ngsi-v2 cursor` followed by `arguments`.
    fn cursor_command(arguments: &[&str]) -> NgsiV2CursorSubcommand {
        let Commands::NgsiV2(command) = Cli::try_parse_from(command_line(arguments)).unwrap().command else {
            panic!("expected the ngsi-v2 command");
        };
        let NgsiV2Subcommand::Cursor(command) = command.command else {
            panic!("expected the cursor command");
        };
        command.command
    }

    fn reset_args(arguments: &[&str]) -> CursorResetArgs {
        let NgsiV2CursorSubcommand::Reset(args) = cursor_command(&[&["reset"], arguments].concat()) else {
            panic!("expected the reset command");
        };
        args
    }

    #[test]
    fn list_takes_no_arguments_and_show_takes_a_cursor() {
        assert!(matches!(cursor_command(&["list"]), NgsiV2CursorSubcommand::List));
        let NgsiV2CursorSubcommand::Show(shown) = cursor_command(&["show", "madrid-air"]) else {
            panic!("expected the show command");
        };

        assert_eq!(shown.cursor.as_str(), "madrid-air");
    }

    #[test]
    fn the_reset_command_reads_its_cursor_and_target() {
        let args = reset_args(&["madrid-air", "--to", "6h"]);

        assert_eq!(args.cursor.cursor.as_str(), "madrid-air");
        assert_eq!(args.to, Some(TimePoint::Before(Duration::from_hours(6))));
        assert_eq!(
            reset_args(&["madrid-air", "--to", "2026-12-01T00:00:00Z"]).to.map(|to| to.to_string()),
            Some("2026-12-01T00:00:00Z".to_owned())
        );
        assert_eq!(reset_args(&["madrid-air"]).to, None);
    }

    #[test]
    fn a_reset_takes_no_flag_that_narrows_it() {
        let error = Cli::try_parse_from(command_line(&["reset", "madrid-air", "--datastream", "5"])).unwrap_err();

        assert!(error.to_string().contains("unexpected argument '--datastream'"), "{error}");
    }
}
