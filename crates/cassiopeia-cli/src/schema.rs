use crate::error::{CliError, IoAction};
use cassiopeia_ngsi_ld::data_model::DataModel;
use cassiopeia_smart_data_models::{
    catalog::{Caching, Catalog},
    schema_id::SchemaId,
    store::file_system::FileSystemStore,
};
use cassiopeia_tui::editor::printed_mapping::PrintedMapping;
use serde_json::Value;
use std::{fs, path::Path, str::FromStr};

/// Builds a closure that resolves a data model to its dereferenced JSON Schema.
///
/// The closure is what the explorer and wizard call to load a schema; returning a closure keeps the
/// TUI unaware of the catalog. Failures surface as the CLI's own [`CliError`], which the TUI renders
/// through its `Display` bound.
pub fn create_schema_provider(schemas_folder: &Path) -> impl Fn(&DataModel) -> Result<Value, CliError> {
    let schemas_folder = schemas_folder.to_path_buf();

    move |model: &DataModel| -> Result<Value, CliError> {
        let store = FileSystemStore::new(&schemas_folder)?;
        let catalog = Catalog::new(store, Caching::Enabled);
        let id = SchemaId::from_str(&model.to_string())?;

        catalog
            .get_dereferenced_schema(&id)?
            .ok_or_else(|| CliError::SchemaNotFound { model: model.clone() })
    }
}

/// Builds a closure that writes a finished mapping into the mappings folder, under its file name,
/// as the mapping format v5 text the wizard printed.
pub fn create_saver(mappings_folder: &Path) -> impl Fn(&PrintedMapping) -> Result<(), CliError> {
    let mappings_folder = mappings_folder.to_path_buf();

    move |printed: &PrintedMapping| -> Result<(), CliError> {
        let path = mappings_folder.join(printed.file_name());
        fs::write(&path, printed.text()).map_err(|source| CliError::FileOperation {
            source,
            path,
            action: IoAction::Write,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::schema::create_saver;
    use cassiopeia_tui::editor::printed_mapping::PrintedMapping;
    use pretty_assertions::assert_eq;
    use std::{fs, path::PathBuf};
    use tempfile::TempDir;

    #[test]
    fn the_saver_writes_the_printed_text_under_its_file_name() {
        let folder = TempDir::new().unwrap();
        let text = "{\n    version: \"v5\",\n}\n";
        let printed = PrintedMapping::new(PathBuf::from("WeatherObserved.json5"), text.to_owned());

        create_saver(folder.path())(&printed).unwrap();

        assert_eq!(fs::read_to_string(folder.path().join("WeatherObserved.json5")).unwrap(), text);
    }
}
