use cassiopeia_cursor_store::cursor_name::CursorName;
use cassiopeia_time_point::time_point::TimePoint;
use clap::Args;

/// The cursor a command applies to.
#[derive(Args, Debug)]
pub struct CursorArg {
    /// The cursor, as an input's `read.incremental.cursor` names it, such as `air-quality`.
    #[arg(value_name = "CURSOR")]
    pub cursor: CursorName,
}

/// The arguments every cursor reset takes, whatever the kind of input: the cursor, and the point
/// its next cycle reads from.
#[derive(Args, Debug)]
pub struct CursorResetArgs {
    /// The cursor to reset.
    #[command(flatten)]
    pub cursor: CursorArg,

    /// Set the high-water mark of each position reset to this RFC 3339 instant, or to this span
    /// before now, such as `1h`, and forget what it has seen; without it, remove each position
    /// reset. A target after now is refused.
    #[arg(long, value_name = "INSTANT|DURATION")]
    pub to: Option<TimePoint>,
}
