use crate::cli::validation_error::CliValidationError;
use cassiopeia_common::context::{kind::ContextType, mode::AtContextMode};
use clap::Args;
use std::path::PathBuf;
use url::Url;

/// Arguments controlling how the `@context` is attached to written entities.
#[derive(Args, Debug)]
pub struct ContextArgs {
    /// How to attach the `@context` to written entities.
    #[arg(
        short = 'C',
        long = "context",
        value_enum,
        help_heading = "Context",
        value_name = "MODE",
        default_value_t = ContextType::Default,
    )]
    pub kind: ContextType,

    /// Explicit `@context` URL (required when --context is url).
    #[arg(
        long = "context-url",
        help_heading = "Context",
        value_name = "URL",
        required_if_eq("kind", "url"),
        conflicts_with = "file"
    )]
    pub url: Option<Url>,

    /// Local `.jsonld` file to inline as the `@context` (required when --context is local).
    #[arg(
        long = "context-file",
        help_heading = "Context",
        value_name = "FILE",
        required_if_eq("kind", "local"),
        conflicts_with = "url"
    )]
    pub file: Option<PathBuf>,
}

impl ContextArgs {
    /// Resolves the context arguments into an [`AtContextMode`].
    ///
    /// clap parses the URL and enforces the `requires`/`conflicts` relationships; this only
    /// assembles the value.
    ///
    /// # Errors
    ///
    /// Returns [`CliValidationError::MissingContextUrl`] or [`CliValidationError::MissingContextFile`]
    /// when the mode needs a value that was not given.
    pub fn resolve(&self) -> Result<Option<AtContextMode>, CliValidationError> {
        match self.kind {
            ContextType::None => Ok(None),
            ContextType::Default => Ok(Some(AtContextMode::Default)),
            ContextType::Url => {
                // The mode owns its URL, while the parsed command line keeps its own.
                let url = self.url.clone().ok_or(CliValidationError::MissingContextUrl)?;
                Ok(Some(AtContextMode::Explicit(url)))
            }
            ContextType::Local => {
                let path = self.file.clone().ok_or(CliValidationError::MissingContextFile)?;
                Ok(Some(AtContextMode::Local(path)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::cli::{Cli, Commands, context::ContextArgs};
    use cassiopeia_common::context::mode::AtContextMode;
    use clap::Parser;
    use pretty_assertions::assert_eq;
    use std::path::PathBuf;
    use url::Url;

    /// The context arguments of `cassiopeia map -i a.csv -m m.json5 -o out` followed by
    /// `arguments`.
    fn context_args(arguments: &[&str]) -> ContextArgs {
        let command_line = [&["cassiopeia", "map", "-i", "a.csv", "-m", "m.json5", "-o", "out"], arguments].concat();
        let Commands::Map(args) = Cli::try_parse_from(command_line).unwrap().command else {
            panic!("expected the map command");
        };
        args.context
    }

    #[test]
    fn each_mode_resolves_to_its_context() {
        assert_eq!(context_args(&[]).resolve().unwrap(), Some(AtContextMode::Default));
        assert_eq!(context_args(&["-C", "none"]).resolve().unwrap(), None);
        assert_eq!(
            context_args(&["-C", "url", "--context-url", "https://example.org/ctx.jsonld"])
                .resolve()
                .unwrap(),
            Some(AtContextMode::Explicit(Url::parse("https://example.org/ctx.jsonld").unwrap()))
        );
        assert_eq!(
            context_args(&["-C", "local", "--context-file", "ctx.jsonld"]).resolve().unwrap(),
            Some(AtContextMode::Local(PathBuf::from("ctx.jsonld")))
        );
    }

    #[test]
    fn a_context_url_that_is_no_url_is_refused_by_the_parser() {
        let error = Cli::try_parse_from([
            "cassiopeia",
            "map",
            "-i",
            "a.csv",
            "-m",
            "m.json5",
            "-o",
            "out",
            "-C",
            "url",
            "--context-url",
            "ctx",
        ])
        .unwrap_err();

        assert!(error.to_string().contains("--context-url"), "{error}");
    }
}
