//! Why no feedback notice appears.

use strum::Display;

/// Why no feedback notice appears: the first gate that held it back, in the order the gates are
/// checked.
///
/// The text is what `cassiopeia feedback status` prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
pub enum Suppression {
    /// `cassiopeia feedback off` turned notices off.
    #[strum(to_string = "turned off with cassiopeia feedback off")]
    OptedOutByState,
    /// The environment turned notices off.
    #[strum(to_string = "turned off by the environment")]
    OptedOutByEnvironment,
    /// Standard error is not a terminal, so nobody would read the notice.
    #[strum(to_string = "standard error is not a terminal")]
    NotInteractive,
    /// The run is part of continuous integration.
    #[strum(to_string = "running under continuous integration")]
    Ci,
    /// The terminal shows bare text only.
    #[strum(to_string = "the terminal is dumb")]
    DumbTerminal,
    /// Too few runs have completed for a first notice.
    #[strum(to_string = "too few runs")]
    TooFewRuns,
    /// The last notice was shown too recently.
    #[strum(to_string = "the last notice was too recent")]
    TooSoon,
}
