use cassiopeia_common::error::io::{IoAction, IoError};
use cassiopeia_mapping::error::Result;
use std::{
    fs::canonicalize,
    path::{Path, PathBuf},
};

/// One mapping file, however a run's paths name it: its canonical path, so `stations.json5`,
/// `./stations.json5`, an absolute path and a symbolic link to the file are one mapping file, whatever
/// the working directory.
#[derive(Debug, PartialEq, Eq, Hash)]
pub(crate) struct MappingFile(PathBuf);

impl MappingFile {
    /// The mapping file `path` names.
    ///
    /// # Errors
    /// Returns [`MappingError::Io`](cassiopeia_mapping::error::MappingError::Io) when `path` names no
    /// file that can be opened.
    pub(crate) fn of(path: &Path) -> Result<MappingFile> {
        let file = canonicalize(path).map_err(|source| IoError::FileOperation {
            source,
            path: path.to_path_buf(),
            action: IoAction::Open,
        })?;
        Ok(MappingFile(file))
    }
}

#[cfg(test)]
mod tests {
    use crate::mapping_file::MappingFile;
    use cassiopeia_common::error::io::{IoAction, IoError};
    use cassiopeia_mapping::error::MappingError;
    use pretty_assertions::{assert_eq, assert_ne};
    use std::fs;
    use temp_dir::TempDir;

    #[test]
    fn paths_naming_one_file_by_a_dot_or_a_parent_folder_are_one_mapping_file() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("stations.json5");
        fs::write(&path, "{}").unwrap();
        fs::create_dir(dir.path().join("inputs")).unwrap();

        let file = MappingFile::of(&path).unwrap();

        assert_eq!(MappingFile::of(&dir.path().join(".").join("stations.json5")).unwrap(), file);
        assert_eq!(MappingFile::of(&dir.path().join("inputs").join("..").join("stations.json5")).unwrap(), file);
    }

    #[test]
    fn two_files_are_two_mapping_files() {
        let dir = TempDir::new().unwrap();
        let stations = dir.path().join("stations.json5");
        let places = dir.path().join("places.json5");
        fs::write(&stations, "{}").unwrap();
        fs::write(&places, "{}").unwrap();

        assert_ne!(MappingFile::of(&stations).unwrap(), MappingFile::of(&places).unwrap());
    }

    #[test]
    fn a_path_naming_no_file_is_an_error_naming_the_path_as_written() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("absent.json5");

        let Err(error) = MappingFile::of(&path) else {
            panic!("a path naming no file names no mapping file");
        };

        assert!(
            matches!(&error, MappingError::Io(IoError::FileOperation { path: failed, action: IoAction::Open, .. }) if *failed == path),
            "{error:?}"
        );
    }
}
