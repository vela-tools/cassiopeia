use crate::shapefile::{bundle::ExtractedBundle, error::ShapefileIngestError};
use cassiopeia_common::collection::CollectionName;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

/// The zip local-file-header magic (`PK\x03\x04`) that opens a shapefile bundle.
const ZIP_MAGIC: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];
/// The four-octet big-endian file code (9994) a `.shp` main file opens with.
const SHP_FILE_CODE: [u8; 4] = [0x00, 0x00, 0x27, 0x0A];

/// The physical carrier of a shapefile input, chosen from the collected file's leading bytes rather
/// than its declared extension (a remote `.zip` is downloaded under a `.shp` name, so the content, not
/// the name, is authoritative).
#[derive(Debug)]
pub enum ShapefileSource {
    /// A bare local `.shp` main file; its `.dbf`/`.shx`/`.prj`/`.cpg` companions are read from the
    /// same directory.
    Bare(PathBuf),
    /// A `.zip` bundle whose `.shp` layers and their companions are extracted before reading.
    Zip(PathBuf),
}

/// One discovered shapefile layer: its `.shp` path and the collection it routes to.
pub struct Layer {
    /// The `.shp` main file to open; its companions sit beside it.
    pub shp_path: PathBuf,
    /// The collection this layer's records carry: `None` for a lone layer, the layer basename when a
    /// bundle holds several, mirroring how a folder-less KML placemark or a single-sheet workbook
    /// degrades to no collection.
    pub collection: Option<CollectionName>,
}

/// The layers discovered from a source, plus the temporary directory holding any extracted zip members.
pub struct DiscoveredLayers {
    /// Kept alive for the reader's lifetime: its `Drop` deletes the extracted members, so it must
    /// outlive every layer read. `None` for a bare `.shp`, whose files are already on disk.
    pub extraction: Option<TempDir>,
    /// The layers to read, in deterministic order.
    pub layers: Vec<Layer>,
}

impl ShapefileSource {
    /// Chooses the carrier from the leading bytes of the collected file.
    ///
    /// # Errors
    ///
    /// Returns [`ShapefileIngestError::Io`] when the file cannot be opened or read, or
    /// [`ShapefileIngestError::UnknownCarrier`] when the leading bytes are neither the zip magic nor the
    /// `.shp` file code.
    pub fn from_path(path: PathBuf) -> Result<ShapefileSource, ShapefileIngestError> {
        let mut file = File::open(&path).map_err(|source| ShapefileIngestError::Io { source, path: path.clone() })?;
        let mut header = [0u8; 4];
        let mut filled = 0;
        while filled < header.len() {
            let read = file
                .read(&mut header[filled..])
                .map_err(|source| ShapefileIngestError::Io { source, path: path.clone() })?;
            if read == 0 {
                break;
            }
            filled += read;
        }

        let header = &header[..filled];
        if header.starts_with(&ZIP_MAGIC) {
            Ok(ShapefileSource::Zip(path))
        } else if header.starts_with(&SHP_FILE_CODE) {
            Ok(ShapefileSource::Bare(path))
        } else {
            Err(ShapefileIngestError::UnknownCarrier)
        }
    }

    /// Discovers the layers this source carries, extracting a zip bundle to a temporary directory first.
    ///
    /// # Errors
    ///
    /// Returns [`ShapefileIngestError`] when the bundle cannot be opened or extracted, when its layer
    /// files declare more than it may inflate to, or when it holds no `.shp` layer.
    pub fn discover(&self) -> Result<DiscoveredLayers, ShapefileIngestError> {
        match self {
            ShapefileSource::Bare(shp_path) => Ok(DiscoveredLayers {
                extraction: None,
                layers: vec![Layer {
                    shp_path: shp_path.clone(),
                    collection: None,
                }],
            }),
            ShapefileSource::Zip(archive_path) => discover_zip(archive_path),
        }
    }
}

/// Extracts the layer files of a zip bundle to a temporary directory only the user running
/// Cassiopeia can open, and discovers its `.shp` layers.
fn discover_zip(archive_path: &Path) -> Result<DiscoveredLayers, ShapefileIngestError> {
    let ExtractedBundle {
        directory: extraction,
        mut shp_paths,
    } = ExtractedBundle::extract(archive_path)?;

    if shp_paths.is_empty() {
        return Err(ShapefileIngestError::NoLayers);
    }

    shp_paths.sort();
    let single_layer = shp_paths.len() == 1;
    let layers = shp_paths
        .into_iter()
        .map(|shp_path| {
            let collection = if single_layer {
                None
            } else {
                shp_path.file_stem().and_then(|stem| stem.to_str()).map(CollectionName::from)
            };
            Layer { shp_path, collection }
        })
        .collect();

    Ok(DiscoveredLayers {
        extraction: Some(extraction),
        layers,
    })
}

#[cfg(test)]
mod tests {
    use crate::shapefile::layer::ShapefileSource;
    use pretty_assertions::assert_eq;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use std::{
        fs::{self, File},
        io::Write,
        path::{Path, PathBuf},
    };
    use tempfile::TempDir;
    use zip::{ZipWriter, write::SimpleFileOptions};

    /// Writes a zip bundle of one layer's `.shp`, `.shx` and `.dbf` into `folder` and returns its
    /// path. Discovery only extracts the members, so they need not hold a readable layer.
    fn bundle(folder: &Path) -> PathBuf {
        let path = folder.join("stations.zip");
        let mut archive = ZipWriter::new(File::create(&path).unwrap());
        for name in ["stations.shp", "stations.shx", "stations.dbf"] {
            archive.start_file(name, SimpleFileOptions::default()).unwrap();
            archive.write_all(b"layer").unwrap();
        }
        archive.finish().unwrap();
        path
    }

    #[test]
    fn a_zip_bundle_s_layer_is_extracted_into_the_extraction_folder() {
        let input = TempDir::new().unwrap();

        let discovered = ShapefileSource::Zip(bundle(input.path())).discover().unwrap();

        let extraction = discovered.extraction.unwrap();
        let shp_paths: Vec<&Path> = discovered.layers.iter().map(|layer| layer.shp_path.as_path()).collect();
        assert_eq!(shp_paths, [extraction.path().join("stations.shp").as_path()]);
    }

    #[cfg(unix)]
    #[test]
    fn a_zip_bundle_is_extracted_into_a_folder_only_the_user_running_cassiopeia_can_open() {
        let input = TempDir::new().unwrap();

        let discovered = ShapefileSource::Zip(bundle(input.path())).discover().unwrap();

        let extraction = discovered.extraction.unwrap();
        assert_eq!(fs::metadata(extraction.path()).unwrap().permissions().mode() & 0o777, 0o700);
    }
}
