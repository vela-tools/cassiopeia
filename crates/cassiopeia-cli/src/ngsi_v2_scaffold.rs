use crate::{
    error::{CliError, IoAction, Result},
    scaffold_mappings_list::mappings_list,
};
use cassiopeia_ngsi_ld::qualified_data_model::QualifiedDataModel;
use cassiopeia_ngsi_v2::{entity::entity_type::EntityType, snapshot::reader::SnapshotReader};
use cassiopeia_ngsi_v2_scaffold::{
    name_allocation::{Candidate, NameComparison, Standing, allocate},
    observed_type::ObservedType,
    observed_types::ObservedTypes,
    percent_decoding::PercentDecoding,
    scaffold::scaffold,
    type_naming::TypeNaming,
    type_notes::TypeNotes,
};
use cassiopeia_smart_data_models::{
    catalog::{Caching, Catalog},
    store::file_system::FileSystemStore,
};
use cassiopeia_writer::file::type_file_stem::TypeFileStem;
use std::{
    fs::{File, OpenOptions, create_dir_all},
    io::{BufReader, ErrorKind, Write},
    iter,
    path::{Path, PathBuf},
};

/// The stem of the file a scaffold lists its mappings in, beside them.
const MAPPINGS_LIST_STEM: &str = "mappings";

/// The extension every mapping file, and the list, is written with.
const MAPPING_EXTENSION: &str = "json5";

/// What `ngsi-v2 scaffold` writes, whatever it reads: where, of which types, and how.
#[derive(Debug, Clone, Copy)]
pub struct ScaffoldTarget<'r> {
    /// The folder the mappings are written into.
    pub output: &'r Path,
    /// The NGSI-v2 types written, as served; every type read when empty.
    pub types: &'r [EntityType],
    /// Whether text values are percent-decoded.
    pub decoding: PercentDecoding,
    /// The folder the Smart Data Models catalog is kept in, which may hold none.
    pub schemas_folder: &'r Path,
}

/// What `ngsi-v2 scaffold` reads from a snapshot and writes.
#[derive(Debug, Clone, Copy)]
pub struct ScaffoldRequest<'r> {
    /// The snapshot read.
    pub snapshot: &'r Path,
    /// What is written, and where.
    pub target: ScaffoldTarget<'r>,
}

/// What `ngsi-v2 scaffold` wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScaffoldOutcome {
    /// The list of the mappings written, as a manifest's `mappings`.
    pub list: PathBuf,
    /// The mappings written, in the order of their NGSI-v2 types.
    pub mappings: Vec<PathBuf>,
    /// The notes of what a person has to check, type by type in the order of the types written.
    pub notes: Vec<TypeNotes>,
}

/// Writes a first mapping of every entity type the snapshot `request` names holds, or of each type
/// it names, into its output folder, with the list that routes each type to its mapping.
///
/// The snapshot is read one entity at a time and never held whole, then written as
/// [`write_scaffold`] writes what was read.
///
/// # Errors
/// Returns [`CliError::FileOperation`] and [`CliError::Snapshot`] for a snapshot that cannot be read,
/// [`CliError::TypeNotInSnapshot`] for a type it holds no entity of, and every error
/// [`write_scaffold`] returns.
pub fn scaffold_snapshot(request: ScaffoldRequest<'_>) -> Result<ScaffoldOutcome> {
    let observed = observed_snapshot(request.snapshot)?;
    let selected = selected_types(&observed, request.target.types)?;
    write_scaffold(&observed, selected, request.target)
}

/// Writes a first mapping of each type of `selected`, each once and sorted by type, into the output
/// folder of `target`, with the list that routes each type to its mapping, and returns what was
/// written and the notes on it.
///
/// Every type `observed` holds is a type a relationship may point at, whether a mapping is written
/// for it or not. A mapping is named after the NGSI-LD type it writes, as the file output names a
/// type's file, and numbered where another file written has that name (see [`mapping_files`]).
/// Every file is checked before any is written: none is ever overwritten.
///
/// # Errors
/// Returns [`CliError::Sdm`] for a catalog that is there and cannot be read, [`CliError::Scaffold`]
/// for a mapping the rules cannot write, [`CliError::FileAlreadyExists`] for a file that is there,
/// and [`CliError::FileOperation`] for one that cannot be written.
pub(crate) fn write_scaffold(observed: &ObservedTypes, mut selected: Vec<&ObservedType>, target: ScaffoldTarget<'_>) -> Result<ScaffoldOutcome> {
    selected.sort_by(|first, second| first.entity_type().cmp(second.entity_type()));
    selected.dedup_by(|first, second| first.entity_type() == second.entity_type());
    let selected = selected;
    let naming = TypeNaming::new(observed.entity_types())?;
    let catalog = catalog_models(target.schemas_folder)?;
    let mut stems = Vec::with_capacity(selected.len());
    let mut texts = Vec::with_capacity(selected.len());
    let mut notes = Vec::with_capacity(selected.len());
    for observed_type in &selected {
        let (entity_types, text, type_notes) = scaffold(observed_type, &naming, &catalog, target.decoding)?.into_parts();
        stems.push(TypeFileStem::of(&entity_types));
        texts.push(text);
        notes.push(type_notes);
    }
    let files = mapping_files(&stems);
    let listed: Vec<(&EntityType, &str)> = selected
        .iter()
        .map(|observed_type| observed_type.entity_type())
        .zip(files.iter().map(String::as_str))
        .collect();
    let list = (target.output.join(format!("{MAPPINGS_LIST_STEM}.{MAPPING_EXTENSION}")), mappings_list(&listed));
    let mappings: Vec<(PathBuf, String)> = files.iter().map(|file| target.output.join(file)).zip(texts).collect();
    write_new(target.output, &mappings.iter().chain(iter::once(&list)).collect::<Vec<_>>())?;
    Ok(ScaffoldOutcome {
        list: list.0,
        mappings: mappings.into_iter().map(|(path, _)| path).collect(),
        notes,
    })
}

/// What was seen of every entity type of the snapshot at `path`, read one entity at a time.
fn observed_snapshot(path: &Path) -> Result<ObservedTypes> {
    let file = File::open(path).map_err(|source| CliError::FileOperation {
        source,
        path: path.to_path_buf(),
        action: IoAction::Open,
    })?;
    let unreadable = |source| CliError::Snapshot {
        path: path.to_path_buf(),
        source,
    };
    let (_, lines) = SnapshotReader::open(BufReader::new(file)).map_err(unreadable)?;
    let mut observed = ObservedTypes::default();
    for line in lines {
        let (_, line) = line.map_err(unreadable)?;
        observed.fold(line.into_entity());
    }
    Ok(observed)
}

/// What was seen of each type `named` names, or of every type when it names none.
///
/// # Errors
/// Returns [`CliError::TypeNotInSnapshot`] for a type `named` names that `observed` does not hold.
fn selected_types<'o>(observed: &'o ObservedTypes, named: &[EntityType]) -> Result<Vec<&'o ObservedType>> {
    if named.is_empty() {
        return Ok(observed.iter().collect());
    }
    named
        .iter()
        .map(|entity_type| {
            observed.get(entity_type).ok_or_else(|| CliError::TypeNotInSnapshot {
                // The refusal names the type apart from the command line it was read from.
                entity_type: entity_type.clone(),
            })
        })
        .collect()
}

/// Every Smart Data Model of the catalog kept in `schemas_folder`, or none when no catalog was ever
/// downloaded there.
fn catalog_models(schemas_folder: &Path) -> Result<Vec<QualifiedDataModel>> {
    if !schemas_folder.is_dir() {
        return Ok(Vec::new());
    }
    let catalog = Catalog::new(FileSystemStore::new(schemas_folder)?, Caching::Disabled);
    Ok(catalog
        .list()?
        .iter()
        // A shared schema belongs to no subject repository, so describes no model a note could name.
        .filter_map(|id| QualifiedDataModel::try_from(id).ok())
        .collect())
}

/// The file name of the mapping of each type the file output names `stems`, in their order: the
/// stem, numbered `_2`, `_3` and so on where the list, or a mapping before it, has that name.
///
/// Names are compared without regard to case, since a file system that does not tell `Device.json5`
/// from `device.json5` would otherwise write two mappings into one file, so no two files written are
/// ever one.
fn mapping_files(stems: &[TypeFileStem]) -> Vec<String> {
    let list = Candidate {
        text: MAPPINGS_LIST_STEM.to_owned(),
        standing: Standing::Kept,
        owner: (),
    };
    let mappings = stems.iter().map(|stem| Candidate {
        text: stem.to_string(),
        standing: Standing::Numbered,
        owner: (),
    });
    allocate(iter::once(list).chain(mappings).collect(), NameComparison::IgnoringCase)
        .into_iter()
        .skip(1)
        .map(|allocated| format!("{}.{MAPPING_EXTENSION}", allocated.text))
        .collect()
}

/// Writes every file of `files` into `folder`, creating it when missing, once none is known to be
/// there: a file that is there fails before anything is written.
fn write_new(folder: &Path, files: &[&(PathBuf, String)]) -> Result<()> {
    if let Some((path, _)) = files.iter().find(|(path, _)| path.exists()) {
        // The error names the file apart from the files written.
        return Err(CliError::FileAlreadyExists { path: path.clone() });
    }
    create_dir_all(folder).map_err(|source| CliError::FileOperation {
        source,
        path: folder.to_path_buf(),
        action: IoAction::Create,
    })?;
    for (path, text) in files {
        // A file that appeared since the check is still never overwritten.
        let written = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .and_then(|mut file| file.write_all(text.as_bytes()));
        match written {
            Ok(()) => {}
            Err(source) if source.kind() == ErrorKind::AlreadyExists => return Err(CliError::FileAlreadyExists { path: path.clone() }),
            Err(source) => {
                return Err(CliError::FileOperation {
                    source,
                    path: path.clone(),
                    action: IoAction::Write,
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{
        error::CliError,
        ngsi_v2_scaffold::{ScaffoldOutcome, ScaffoldRequest, ScaffoldTarget, scaffold_snapshot},
    };
    use cassiopeia_ngsi_v2::entity::entity_type::EntityType;
    use cassiopeia_ngsi_v2_scaffold::{percent_decoding::PercentDecoding, type_notes::TypeNotes};
    use cassiopeia_smart_data_models::{
        schema_id::SchemaId,
        store::{ModelCatalog, file_system::FileSystemStore},
    };
    use pretty_assertions::assert_eq;
    use std::{
        fmt::Write,
        fs::{create_dir, read_dir, read_to_string, write},
        path::{Path, PathBuf},
        str::FromStr,
    };
    use tempfile::TempDir;

    /// The `AirQualityObserved` mapping the scaffold writes from `madrid-air-current.jsonl`.
    const AIR_QUALITY_OBSERVED: &str = include_str!("../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/scaffold/AirQualityObserved.json5");

    /// The `Device` mapping the scaffold writes from `madrid-air-current.jsonl`.
    const DEVICE: &str = include_str!("../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/scaffold/Device.json5");

    /// The `Alert` mapping the scaffold writes from `madrid-air-current.jsonl`.
    const ALERT: &str = include_str!("../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/scaffold/Alert.json5");

    /// The list the scaffold writes beside those mappings.
    const MAPPINGS: &str = include_str!("../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/scaffold/mappings.json5");

    /// The header line of a snapshot written in a test.
    const HEADER: &str = r#"{"ngsiV2Snapshot":1,"apiRoot":"https://orion.example.org/v2","read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#;

    /// The snapshot of E1 to E5.
    fn madrid() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../cassiopeia-pipeline/tests/fixtures/ngsi-v2/madrid-air-current.jsonl")
    }

    /// Scaffolds `snapshot` into the folder `out` of `dir`, limited to `types`, decoded as `decoding`,
    /// with no catalog.
    fn scaffolded(dir: &TempDir, snapshot: &Path, types: &[&str], decoding: PercentDecoding) -> Result<ScaffoldOutcome, CliError> {
        let types: Vec<EntityType> = types.iter().map(|served| EntityType::from((*served).to_owned())).collect();
        scaffold_snapshot(ScaffoldRequest {
            snapshot,
            target: ScaffoldTarget {
                output: &dir.path().join("out"),
                types: &types,
                decoding,
                schemas_folder: &dir.path().join("schemas"),
            },
        })
    }

    /// A snapshot in `dir` holding one entity of each type of `types`, each with one `Number`.
    fn snapshot_of(dir: &TempDir, types: &[&str]) -> PathBuf {
        let snapshot = dir.path().join("snapshot.jsonl");
        let mut lines = format!("{HEADER}\n");
        for (index, entity_type) in types.iter().enumerate() {
            writeln!(
                lines,
                "{{\"entity\":{{\"id\":\"e-{index}\",\"type\":\"{entity_type}\",\"n\":{{\"type\":\"Number\",\"value\":1,\"metadata\":{{}}}}}}}}"
            )
            .unwrap();
        }
        write(&snapshot, lines).unwrap();
        snapshot
    }

    /// The notes of `outcome`, each as the line printed.
    fn note_lines(outcome: &ScaffoldOutcome) -> Vec<String> {
        outcome.notes.iter().flat_map(TypeNotes::lines).map(|line| line.to_string()).collect()
    }

    /// The names of the files in the folder `out` of `dir`, sorted.
    fn written(dir: &TempDir) -> Vec<String> {
        let mut names: Vec<String> = read_dir(dir.path().join("out"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// The text of the file `name` in the folder `out` of `dir`.
    fn text(dir: &TempDir, name: &str) -> String {
        read_to_string(dir.path().join("out").join(name)).unwrap()
    }

    #[test]
    fn scaffold_writes_one_mapping_per_type_from_a_snapshot() {
        let dir = TempDir::new().unwrap();

        let outcome = scaffolded(&dir, &madrid(), &[], PercentDecoding::AsServed).unwrap();

        assert_eq!(written(&dir), ["AirQualityObserved.json5", "Alert.json5", "Device.json5", "mappings.json5"]);
        assert_eq!(text(&dir, "AirQualityObserved.json5"), AIR_QUALITY_OBSERVED);
        assert_eq!(text(&dir, "Device.json5"), DEVICE);
        assert_eq!(text(&dir, "Alert.json5"), ALERT);
        assert_eq!(text(&dir, "mappings.json5"), MAPPINGS);
        assert_eq!(outcome.list, dir.path().join("out").join("mappings.json5"));
        assert_eq!(outcome.mappings.len(), 3);
    }

    #[test]
    fn scaffold_limits_itself_to_the_named_types() {
        let dir = TempDir::new().unwrap();

        scaffolded(&dir, &madrid(), &["Device"], PercentDecoding::AsServed).unwrap();

        assert_eq!(written(&dir), ["Device.json5", "mappings.json5"]);
        assert_eq!(text(&dir, "Device.json5"), DEVICE);
        assert_eq!(
            text(&dir, "mappings.json5"),
            "[\n    { collection: \"Device\", mapping: \"Device.json5\" },\n]\n"
        );
    }

    #[test]
    fn a_type_that_is_no_type_name_is_written_under_its_repair_and_listed_as_served() {
        let dir = TempDir::new().unwrap();
        let snapshot = dir.path().join("rooms.jsonl");
        write(
            &snapshot,
            format!("{HEADER}\n{{\"entity\":{{\"id\":\"r-1\",\"type\":\"Room-1\",\"floor\":{{\"type\":\"Number\",\"value\":1,\"metadata\":{{}}}}}}}}\n"),
        )
        .unwrap();

        for types in [&[][..], &["Room-1"][..]] {
            let dir = TempDir::new().unwrap();

            scaffolded(&dir, &snapshot, types, PercentDecoding::AsServed).unwrap();

            assert_eq!(written(&dir), ["Room_1.json5", "mappings.json5"], "{types:?}");
            assert!(text(&dir, "Room_1.json5").contains("type: \"Room_1\""), "{types:?}");
            assert_eq!(
                text(&dir, "mappings.json5"),
                "[\n    { collection: \"Room-1\", mapping: \"Room_1.json5\" },\n]\n",
                "{types:?}"
            );
        }
    }

    #[test]
    fn scaffold_never_overwrites() {
        let dir = TempDir::new().unwrap();
        let out = dir.path().join("out");
        create_dir(&out).unwrap();
        write(out.join("Device.json5"), "kept").unwrap();

        let error = scaffolded(&dir, &madrid(), &[], PercentDecoding::AsServed).unwrap_err();

        assert!(
            matches!(&error, CliError::FileAlreadyExists { path } if *path == out.join("Device.json5")),
            "{error:?}"
        );
        assert_eq!(written(&dir), ["Device.json5"]);
        assert_eq!(text(&dir, "Device.json5"), "kept");
    }

    #[test]
    fn scaffold_reports_what_it_could_not_decide() {
        let dir = TempDir::new().unwrap();

        let outcome = scaffolded(&dir, &madrid(), &[], PercentDecoding::AsServed).unwrap();

        assert_eq!(
            note_lines(&outcome),
            [
                "`AirQualityObserved`: `NO2` has its time under `TimeInstant` in some entities and `timestamp` in others; observedAt reads either",
                "`AirQualityObserved`: `refDevice` is taken to point at `Device`, by its name; check its object and objectType",
                "`Alert`: the service path `/` gives no scope",
                "`Device`: `temperature-max` is no NGSI-LD name; it is written as `temperature_max`",
            ]
        );
    }

    #[test]
    fn percent_decode_is_added_on_request() {
        let dir = TempDir::new().unwrap();

        scaffolded(&dir, &madrid(), &[], PercentDecoding::Decoded).unwrap();

        assert_eq!(
            text(&dir, "Device.json5"),
            DEVICE.replace("{{ attributes.name.value }}", "{{ attributes.name.value | percent_decode }}")
        );
        assert_eq!(
            text(&dir, "AirQualityObserved.json5"),
            AIR_QUALITY_OBSERVED.replace(
                "{{ attributes.NO2.metadata.unitCode.value }}",
                "{{ attributes.NO2.metadata.unitCode.value | percent_decode }}"
            )
        );
        assert_eq!(
            text(&dir, "Alert.json5"),
            ALERT.replace("{{ attributes.description.value }}", "{{ attributes.description.value | percent_decode }}")
        );
    }

    #[test]
    fn a_type_the_snapshot_does_not_hold_is_refused_naming_it() {
        let dir = TempDir::new().unwrap();

        let error = scaffolded(&dir, &madrid(), &["Device", "Devise"], PercentDecoding::AsServed).unwrap_err();

        assert!(
            matches!(&error, CliError::TypeNotInSnapshot { entity_type } if entity_type.as_str() == "Devise"),
            "{error:?}"
        );
        assert!(!dir.path().join("out").exists());
    }

    #[test]
    fn types_that_differ_in_case_alone_and_a_type_named_as_the_list_are_numbered() {
        let dir = TempDir::new().unwrap();
        let snapshot = snapshot_of(&dir, &["device", "mappings", "Device"]);

        let outcome = scaffolded(&dir, &snapshot, &[], PercentDecoding::AsServed).unwrap();

        assert_eq!(written(&dir), ["Device.json5", "device_2.json5", "mappings.json5", "mappings_2.json5"]);
        assert!(text(&dir, "device_2.json5").contains("type: \"device\""));
        assert!(text(&dir, "mappings_2.json5").contains("type: \"mappings\""));
        assert_eq!(
            text(&dir, "mappings.json5"),
            "[\n    { collection: \"Device\", mapping: \"Device.json5\" },\n    { collection: \"device\", mapping: \"device_2.json5\" },\n    { collection: \"mappings\", mapping: \"mappings_2.json5\" },\n]\n"
        );
        assert_eq!(outcome.mappings.len(), 3);
    }

    #[test]
    fn a_snapshot_without_entities_writes_an_empty_list() {
        let dir = TempDir::new().unwrap();
        let snapshot = snapshot_of(&dir, &[]);

        let outcome = scaffolded(&dir, &snapshot, &[], PercentDecoding::AsServed).unwrap();

        assert_eq!(written(&dir), ["mappings.json5"]);
        assert_eq!(text(&dir, "mappings.json5"), "[\n]\n");
        assert_eq!(note_lines(&outcome), Vec::<String>::new());
    }

    #[test]
    fn a_catalog_kept_beside_the_command_names_the_models_of_a_type() {
        let dir = TempDir::new().unwrap();
        FileSystemStore::new(dir.path().join("schemas"))
            .unwrap()
            .record_models(&["dataModel.Environment/AirQualityObserved", "dataModel.Device/Device", "common-schema"].map(|id| SchemaId::from_str(id).unwrap()))
            .unwrap();

        let outcome = scaffolded(&dir, &madrid(), &[], PercentDecoding::AsServed).unwrap();

        assert_eq!(
            note_lines(&outcome),
            [
                "`AirQualityObserved`: `NO2` has its time under `TimeInstant` in some entities and `timestamp` in others; observedAt reads either",
                "`AirQualityObserved`: `refDevice` is taken to point at `Device`, by its name; check its object and objectType",
                "`AirQualityObserved`: Smart Data Models of its name, which dataModel could name: `dataModel.Environment/AirQualityObserved`",
                "`Alert`: the service path `/` gives no scope",
                "`Device`: `temperature-max` is no NGSI-LD name; it is written as `temperature_max`",
                "`Device`: Smart Data Models of its name, which dataModel could name: `dataModel.Device/Device`",
            ]
        );
        assert_eq!(text(&dir, "AirQualityObserved.json5"), AIR_QUALITY_OBSERVED);
    }
}
