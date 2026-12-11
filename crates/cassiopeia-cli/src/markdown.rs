//! Writing the generated reference pages: the command-line reference and the diagnostic codes
//! reference.

use crate::{
    diagnostic_codes_markdown::diagnostic_codes_markdown,
    error::{CliError, IoAction, Result},
};
use clap::CommandFactory;
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};

/// Writes the command-line reference for a clap command tree to `output_path`, returning the path
/// written.
///
/// # Errors
///
/// Returns [`CliError`] when the generated Markdown cannot be written to `output_path`.
pub fn write_command_reference<T: CommandFactory>(output_path: &Path) -> Result<PathBuf> {
    write_markdown(output_path, &clap_markdown::help_markdown::<T>())
}

/// Writes the diagnostic codes reference to `output_path`, returning the path written.
///
/// # Errors
///
/// Returns [`CliError`] when the generated Markdown cannot be written to `output_path`.
pub fn write_diagnostic_codes_reference(output_path: &Path) -> Result<PathBuf> {
    write_markdown(output_path, &diagnostic_codes_markdown())
}

/// Writes `markdown` to `output_path`, replacing what was there, and returns the path written.
fn write_markdown(output_path: &Path, markdown: &str) -> Result<PathBuf> {
    let mut file = File::create(output_path).map_err(|source| CliError::FileOperation {
        source,
        path: output_path.to_path_buf(),
        action: IoAction::Create,
    })?;

    file.write_all(markdown.as_bytes()).map_err(|source| CliError::FileOperation {
        source,
        path: output_path.to_path_buf(),
        action: IoAction::Write,
    })?;

    Ok(output_path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use crate::{diagnostic_codes_markdown::diagnostic_codes_markdown, error::CliError, markdown::write_diagnostic_codes_reference};
    use pretty_assertions::assert_eq;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn writing_the_diagnostic_codes_reference_writes_the_rendered_page_and_returns_its_path() {
        let folder = tempdir().unwrap();
        let path = folder.path().join("diagnostic-codes.md");

        let written = write_diagnostic_codes_reference(&path).unwrap();

        assert_eq!(written, path);
        assert_eq!(fs::read_to_string(&path).unwrap(), diagnostic_codes_markdown());
    }

    #[test]
    fn writing_into_a_missing_folder_reports_the_path_it_could_not_create() {
        let folder = tempdir().unwrap();
        let path = folder.path().join("missing").join("diagnostic-codes.md");

        let error = write_diagnostic_codes_reference(&path).unwrap_err();

        assert!(matches!(error, CliError::FileOperation { path: failed, .. } if failed == path));
    }
}
