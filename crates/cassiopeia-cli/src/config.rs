use cassiopeia_configuration::download::Download;
use std::path::Path;

/// The settings the CLI command handlers need: where schemas and mappings live, and how the schema
/// downloader should pace itself.
pub struct CliConfig<'config> {
    /// The folder the Smart Data Models schemas are stored in and read from.
    pub schemas_folder: &'config Path,
    /// The folder finished mappings are written to.
    pub mappings_folder: &'config Path,
    /// The pacing of the schema downloader: retries, backoff, concurrency and timeout.
    pub download: &'config Download,
}
