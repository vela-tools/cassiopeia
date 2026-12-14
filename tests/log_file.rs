//! A run writes its log file into the log folder its configuration names, as the default
//! configuration does into `/var/log/cassiopeia/logs` in the container image, and runs on without
//! one, warning once, where that folder cannot be written.

use pretty_assertions::assert_eq;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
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

/// The tail of the warning a command gives when it cannot open its log file.
const NO_LOG_FILE: &str = "so this command writes no log file";

/// The name of every file in `folder`, in order.
fn file_names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// Runs `cassiopeia map` over the stations in `root`, writing entities to `root/out` and its log
/// file into `logs`, with every other folder the run keeps files in under `root`, so nothing outside
/// it shapes the run.
fn map_stations(root: &Path, logs: &Path) -> Output {
    fs::write(root.join("stations.csv"), STATIONS).unwrap();
    fs::write(root.join("station.json5"), MAPPING).unwrap();
    fs::write(root.join("config.toml"), "").unwrap();
    fs::create_dir(root.join("tmp")).unwrap();

    Command::new(env!("CARGO_BIN_EXE_cassiopeia"))
        .current_dir(root)
        .arg("--config")
        .arg(root.join("config.toml"))
        .args(["map", "-i", "stations.csv", "-m", "station.json5", "-w", "file", "-o", "out"])
        .env("CASSIOPEIA_SCHEMAS__FOLDER", root.join("schemas"))
        .env("CASSIOPEIA_MAPPINGS__FOLDER", root.join("mappings"))
        .env("CASSIOPEIA_CURSORS__FOLDER", root.join("cursors"))
        .env("CASSIOPEIA_LOGGER__FILE__DIRECTORY", logs)
        .env("TMPDIR", root.join("tmp"))
        .output()
        .unwrap()
}

#[test]
fn a_run_writes_its_log_file_into_the_configured_log_folder() {
    let folder = TempDir::new().unwrap();
    let root = folder.path();
    let logs = root.join("logs");

    let output = map_stations(root, &logs);

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(!stderr.contains(NO_LOG_FILE), "{stderr}");
    assert!(!stderr.contains("log directory"), "the appender printed a line of its own: {stderr}");
    let names = file_names(&logs);
    // A run that crosses midnight, UTC, goes on in the next day's file, so the folder holds two.
    assert!(matches!(names.len(), 1 | 2), "{names:?}");
    assert!(names.iter().all(|name| name.starts_with("cassiopeia.log.")), "{names:?}");
    let log: String = names.iter().map(|name| fs::read_to_string(logs.join(name)).unwrap()).collect();
    assert!(!log.is_empty(), "the run wrote nothing to its log file");
}

#[test]
fn a_log_folder_that_cannot_be_written_warns_once_and_the_run_carries_on_without_it() {
    let folder = TempDir::new().unwrap();
    let root = folder.path();
    // A folder inside a regular file can be neither created nor written, whichever user runs the
    // test, `root` included, as a read-only file system refuses it in a container.
    fs::write(root.join("blocker"), "").unwrap();
    let logs = root.join("blocker").join("logs");

    let output = map_stations(root, &logs);

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(stderr.matches(NO_LOG_FILE).count(), 1, "{stderr}");
    assert!(stderr.contains(&logs.display().to_string()), "the warning does not name the folder: {stderr}");
    assert!(!file_names(&root.join("out")).is_empty(), "the run wrote no entities");
}
