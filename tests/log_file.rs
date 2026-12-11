//! A run writes its log file into the log folder its configuration names, as the default
//! configuration does into `/var/log/cassiopeia/logs` in the container image.

use pretty_assertions::assert_eq;
use std::{fs, path::Path, process::Command};
use temp_dir::TempDir;

/// The CSV document the run reads: two stations.
const STATIONS: &str = "id,name\nS1,Centrum\nS2,Haven\n";

/// A mapping of the stations into `Station` entities.
const MAPPING: &str = r#"{
    version: "v4",
    dataModel: "Station",
    identity: { entityName: "{{ id }}" },
    attributes: {
        name: { source: "{{ name }}" },
    },
}"#;

/// The name of every file in `folder`, in order.
fn file_names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_run_writes_its_log_file_into_the_configured_log_folder() {
    let folder = TempDir::new().unwrap();
    let root = folder.path();
    fs::write(root.join("stations.csv"), STATIONS).unwrap();
    fs::write(root.join("station.json5"), MAPPING).unwrap();
    fs::write(root.join("config.toml"), "").unwrap();
    fs::create_dir(root.join("tmp")).unwrap();
    let logs = root.join("logs");

    let output = Command::new(env!("CARGO_BIN_EXE_cassiopeia"))
        .current_dir(root)
        .arg("--config")
        .arg(root.join("config.toml"))
        .args(["map", "-i", "stations.csv", "-m", "station.json5", "-w", "file", "-o", "out"])
        .env("CASSIOPEIA_SCHEMAS__FOLDER", root.join("schemas"))
        .env("CASSIOPEIA_MAPPINGS__FOLDER", root.join("mappings"))
        .env("CASSIOPEIA_CURSORS__FOLDER", root.join("cursors"))
        .env("CASSIOPEIA_LOGGER__FILE__DIRECTORY", &logs)
        .env("TMPDIR", root.join("tmp"))
        .output()
        .unwrap();

    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let names = file_names(&logs);
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(names[0].starts_with("cassiopeia.log."), "{names:?}");
    let log = fs::read_to_string(logs.join(&names[0])).unwrap();
    assert!(!log.is_empty(), "the run wrote nothing to its log file");
}
