use clap::{Args, Subcommand};

/// The `feedback` command: the occasional notice inviting feedback on Cassiopeia.
#[derive(Args, Debug)]
pub struct FeedbackCommand {
    /// The feedback action to run.
    #[command(subcommand)]
    pub command: FeedbackSubcommand,
}

/// The actions of the `feedback` command.
#[derive(Subcommand, Debug)]
pub enum FeedbackSubcommand {
    /// Allow the occasional feedback notice again.
    On,

    /// Stop feedback notices for good.
    Off,

    /// Show whether feedback notices are on, what is counted, and whether the next one is due or what
    /// holds it back.
    Status,
}

#[cfg(test)]
mod tests {
    use crate::cli::{Cli, Commands, feedback::FeedbackSubcommand};
    use clap::Parser;

    fn parsed(arguments: &[&str]) -> FeedbackSubcommand {
        let Commands::Feedback(command) = Cli::try_parse_from(arguments).expect("the arguments must parse").command else {
            panic!("expected the feedback command");
        };
        command.command
    }

    #[test]
    fn each_feedback_action_parses() {
        assert!(matches!(parsed(&["cassiopeia", "feedback", "on"]), FeedbackSubcommand::On));
        assert!(matches!(parsed(&["cassiopeia", "feedback", "off"]), FeedbackSubcommand::Off));
        assert!(matches!(parsed(&["cassiopeia", "feedback", "status"]), FeedbackSubcommand::Status));
    }

    #[test]
    fn the_feedback_command_needs_an_action() {
        assert!(Cli::try_parse_from(["cassiopeia", "feedback"]).is_err());
    }
}
