use crate::cli::ngsi_v2_cursor::NgsiV2CursorCommand;
use clap::{Parser, Subcommand};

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
    /// Inspect and reset the cursors of incremental reads.
    #[command(arg_required_else_help = true)]
    Cursor(NgsiV2CursorCommand),
}
