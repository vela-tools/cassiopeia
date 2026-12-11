use crate::shapefile::error::ShapefileIngestError;
use cassiopeia_private_folder::private_folder::create_private_folder;
use std::{
    env,
    ffi::OsString,
    fs::File,
    io::{self, Read, Seek},
    path::{Path, PathBuf},
};
use tempfile::TempDir;
use zip::{ZipArchive, result::ZipError};

/// How many times its compressed length deflate can expand data to: a length and distance pair copies
/// at most 258 bytes and takes at least 2 bits to code.
///
/// The files of a zip archive that are each compressed once, with deflate or not at all, can therefore
/// never inflate to more than this many times the archive's length. Files that declare more share
/// compressed data with one another or use a method that compresses further, which is how an archive of
/// a few kilobytes can be made to inflate to terabytes.
pub const DEFLATE_MAX_EXPANSION: u64 = 1032;

/// The extensions of the files a Shapefile layer is read from: the `.shp` main file, its `.shx` index,
/// its `.dbf` attribute table, its `.prj` coordinate reference system and its `.cpg` code page.
const LAYER_FILE_EXTENSIONS: [&str; 5] = ["shp", "shx", "dbf", "prj", "cpg"];

/// The layer files of a zip bundle, extracted to a temporary directory only the user running
/// Cassiopeia can open.
pub struct ExtractedBundle {
    /// The directory holding the extracted files. Its `Drop` deletes them.
    pub directory: TempDir,
    /// The extracted `.shp` main files, in the order the archive lists them.
    pub shp_paths: Vec<PathBuf>,
}

/// One layer file of a zip bundle.
struct LayerFile {
    /// The file's index in the archive.
    index: usize,
    /// The file's name without its folders, which it is extracted under.
    name: OsString,
    /// The uncompressed size the archive declares for the file.
    declared_size: u64,
}

impl ExtractedBundle {
    /// Extracts the layer files of the zip bundle at `archive_path` to a new temporary directory only
    /// the user running Cassiopeia can open.
    ///
    /// Only the files a layer is read from are extracted, matched by extension in any ASCII case. The
    /// others, such as metadata and spatial indexes, never reach the disk. Each file is extracted under
    /// its name without its folders, so that a layer's files sit side by side wherever the archive
    /// places them.
    ///
    /// Before any file is extracted, the uncompressed sizes the archive declares for the layer files
    /// are added up, and an archive declaring more than [`DEFLATE_MAX_EXPANSION`] times its own length
    /// is refused. The sum bounds what is written to disk, because the zip reader fails a file once it
    /// inflates past its declared size. A deflated archive stays within the bound however blank its
    /// attribute table is, whereas a limit below it would refuse tables of wide, mostly empty text
    /// fields, which deflate shrinks several hundred times.
    ///
    /// # Errors
    ///
    /// Returns [`ShapefileIngestError::Io`] when the archive or an extracted file cannot be read or
    /// written, or a file inflates past its declared size, [`ShapefileIngestError::Zip`] when the
    /// archive cannot be read as a zip archive, and [`ShapefileIngestError::InflatesPastLimit`] when its
    /// layer files declare more than the archive may inflate to.
    pub fn extract(archive_path: &Path) -> Result<ExtractedBundle, ShapefileIngestError> {
        let archive_error = |source| ShapefileIngestError::Io {
            source,
            path: archive_path.to_path_buf(),
        };
        let file = File::open(archive_path).map_err(archive_error)?;
        let length = file.metadata().map_err(archive_error)?.len();
        let mut archive = ZipArchive::new(file)?;

        let layer_files = layer_files(&archive)?;
        let declared = layer_files
            .iter()
            .fold(0_u64, |total, layer_file| total.saturating_add(layer_file.declared_size));
        let limit = length.saturating_mul(DEFLATE_MAX_EXPANSION);
        if declared > limit {
            return Err(ShapefileIngestError::InflatesPastLimit { declared, limit });
        }

        let directory = create_private_folder(&env::temp_dir()).map_err(archive_error)?;
        let mut shp_paths = Vec::new();
        for layer_file in layer_files {
            let path = directory.path().join(&layer_file.name);
            extract_file(&mut archive, layer_file.index, &path)?;
            if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("shp")) {
                shp_paths.push(path);
            }
        }

        Ok(ExtractedBundle { directory, shp_paths })
    }
}

/// The archive's layer files, in the order it lists them.
fn layer_files<R: Read + Seek>(archive: &ZipArchive<R>) -> Result<Vec<LayerFile>, ZipError> {
    (0..archive.len())
        .filter_map(|index| {
            archive
                .by_index_data(index)
                .map(|entry| {
                    let name = entry
                        .enclosed_name()
                        .and_then(|path| path.file_name().map(ToOwned::to_owned))
                        .filter(|name| !entry.is_dir() && is_layer_file(Path::new(name)))?;
                    Some(LayerFile {
                        index,
                        name,
                        declared_size: entry.size(),
                    })
                })
                .transpose()
        })
        .collect()
}

fn is_layer_file(name: &Path) -> bool {
    name.extension()
        .is_some_and(|extension| LAYER_FILE_EXTENSIONS.iter().any(|known| extension.eq_ignore_ascii_case(known)))
}

/// Writes the archive's file at `index` to `path`.
fn extract_file<R: Read + Seek>(archive: &mut ZipArchive<R>, index: usize, path: &Path) -> Result<(), ShapefileIngestError> {
    let file_error = |source| ShapefileIngestError::Io {
        source,
        path: path.to_path_buf(),
    };
    let mut entry = archive.by_index(index)?;
    let mut out = File::create(path).map_err(file_error)?;
    io::copy(&mut entry, &mut out).map_err(file_error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::shapefile::{
        bundle::{DEFLATE_MAX_EXPANSION, ExtractedBundle},
        error::ShapefileIngestError,
    };
    use pretty_assertions::assert_eq;
    use std::{
        fs,
        io::{Cursor, Write},
        ops::Range,
        path::{Path, PathBuf},
    };
    use temp_dir::TempDir;
    use zip::{ZipWriter, write::SimpleFileOptions};

    /// The length of the fixed part of a central directory file header (PKWARE APPNOTE 4.3.12).
    const HEADER_LENGTH: usize = 46;
    /// The length of an end of central directory record without a comment (PKWARE APPNOTE 4.3.16).
    const END_LENGTH: usize = 22;

    /// Mebibytes of spaces, which deflate shrinks about a thousandfold, as it does a dBase table of
    /// empty text fields.
    fn blank_mebibytes(count: usize) -> Vec<u8> {
        vec![b' '; count << 20]
    }

    fn archive_bytes(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, contents) in files {
            writer.start_file(*name, SimpleFileOptions::default().compression_level(Some(9))).unwrap();
            writer.write_all(contents).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    fn u16_at(bytes: &[u8], offset: usize) -> usize {
        usize::from(u16::from_le_bytes([bytes[offset], bytes[offset + 1]]))
    }

    fn u32_at(bytes: &[u8], offset: usize) -> usize {
        usize::try_from(u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())).unwrap()
    }

    fn set_u16_at(bytes: &mut [u8], offset: usize, value: usize) {
        bytes[offset..offset + 2].copy_from_slice(&u16::try_from(value).unwrap().to_le_bytes());
    }

    fn set_u32_at(bytes: &mut [u8], offset: usize, value: usize) {
        bytes[offset..offset + 4].copy_from_slice(&u32::try_from(value).unwrap().to_le_bytes());
    }

    /// Where the central directory file header of the file named `name` lies in `archive`.
    fn header_of(archive: &[u8], name: &str) -> Range<usize> {
        let end = archive.len() - END_LENGTH;
        let mut start = u32_at(archive, end + 16);
        while start < end {
            let name_length = u16_at(archive, start + 28);
            let length = HEADER_LENGTH + name_length + u16_at(archive, start + 30) + u16_at(archive, start + 32);
            if &archive[start + HEADER_LENGTH..start + HEADER_LENGTH + name_length] == name.as_bytes() {
                return start..start + length;
            }
            start += length;
        }
        panic!("the archive holds no file named {name}");
    }

    /// `archive` with a file for each of `names` that shares the compressed data of the file named
    /// `shared`, as an archive built to inflate far past its length lists them.
    fn sharing(archive: &[u8], shared: &str, names: &[String]) -> Vec<u8> {
        let header = &archive[header_of(archive, shared)];
        let added: Vec<u8> = names
            .iter()
            .flat_map(|name| {
                let mut copy = header[..HEADER_LENGTH].to_vec();
                set_u16_at(&mut copy, 28, name.len());
                set_u16_at(&mut copy, 30, 0);
                set_u16_at(&mut copy, 32, 0);
                copy.extend_from_slice(name.as_bytes());
                copy
            })
            .collect();
        let end = archive.len() - END_LENGTH;
        let mut record = archive[end..].to_vec();
        let files = u16_at(&record, 10) + names.len();
        let directory_length = u32_at(&record, 12) + added.len();
        set_u16_at(&mut record, 8, files);
        set_u16_at(&mut record, 10, files);
        set_u32_at(&mut record, 12, directory_length);
        [&archive[..end], &added, &record].concat()
    }

    /// `archive` with the uncompressed size its central directory declares for the file named `name`
    /// replaced by `size`.
    fn declaring(archive: &[u8], name: &str, size: usize) -> Vec<u8> {
        let mut archive = archive.to_vec();
        let start = header_of(&archive, name).start;
        set_u32_at(&mut archive, start + 24, size);
        archive
    }

    fn written(directory: &TempDir, bytes: &[u8]) -> PathBuf {
        let path = directory.path().join("bundle.zip");
        fs::write(&path, bytes).unwrap();
        path
    }

    fn file_names(directory: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn only_the_files_a_layer_is_read_from_are_extracted() {
        let input = TempDir::new().unwrap();
        let archive = archive_bytes(&[
            ("stations.shp", b"shapes"),
            ("stations.shx", b"index"),
            ("stations.dbf", b"table"),
            ("stations.prj", b"crs"),
            ("stations.cpg", b"UTF-8"),
            ("stations.shp.xml", b"metadata"),
            ("stations.sbn", b"spatial index"),
            ("readme.txt", b"notes"),
        ]);

        let bundle = ExtractedBundle::extract(&written(&input, &archive)).unwrap();

        assert_eq!(
            file_names(bundle.directory.path()),
            ["stations.cpg", "stations.dbf", "stations.prj", "stations.shp", "stations.shx"]
        );
        assert_eq!(bundle.shp_paths, [bundle.directory.path().join("stations.shp")]);
    }

    #[test]
    fn layer_file_extensions_are_matched_in_any_ascii_case() {
        let input = TempDir::new().unwrap();
        let archive = archive_bytes(&[("ROADS.SHP", b"shapes"), ("ROADS.Dbf", b"table"), ("ROADS.TXT", b"notes")]);

        let bundle = ExtractedBundle::extract(&written(&input, &archive)).unwrap();

        assert_eq!(file_names(bundle.directory.path()), ["ROADS.Dbf", "ROADS.SHP"]);
        assert_eq!(bundle.shp_paths, [bundle.directory.path().join("ROADS.SHP")]);
    }

    #[test]
    fn a_layer_file_inside_a_folder_is_extracted_beside_the_others() {
        let input = TempDir::new().unwrap();
        let archive = archive_bytes(&[("data/roads.shp", b"shapes"), ("data/tables/roads.dbf", b"table")]);

        let bundle = ExtractedBundle::extract(&written(&input, &archive)).unwrap();

        assert_eq!(file_names(bundle.directory.path()), ["roads.dbf", "roads.shp"]);
    }

    #[test]
    fn a_table_deflate_shrinks_close_to_its_limit_is_extracted() {
        let input = TempDir::new().unwrap();
        let table = blank_mebibytes(4);
        let archive = archive_bytes(&[("blank.shp", b"shapes"), ("blank.dbf", &table)]);
        assert!(table.len() > archive.len() * 900);

        let bundle = ExtractedBundle::extract(&written(&input, &archive)).unwrap();

        assert_eq!(fs::read(bundle.directory.path().join("blank.dbf")).unwrap(), table);
    }

    #[test]
    fn layer_files_sharing_compressed_data_past_the_limit_are_refused() {
        let input = TempDir::new().unwrap();
        let single = archive_bytes(&[("blank.dbf", &blank_mebibytes(1))]);
        let names: Vec<String> = (1..=4).map(|copy| format!("blank-{copy}.dbf")).collect();
        let archive = sharing(&single, "blank.dbf", &names);
        let limit = u64::try_from(archive.len()).unwrap() * DEFLATE_MAX_EXPANSION;

        let result = ExtractedBundle::extract(&written(&input, &archive));

        assert!(
            matches!(result, Err(ShapefileIngestError::InflatesPastLimit { declared, limit: refused_at }) if declared == 5 << 20 && refused_at == limit),
            "{:?}",
            result.err()
        );
    }

    #[test]
    fn files_no_layer_is_read_from_do_not_count_towards_the_limit() {
        let input = TempDir::new().unwrap();
        let single = archive_bytes(&[("roads.shp", b"shapes"), ("roads.dbf", b"table"), ("pad.bin", &blank_mebibytes(1))]);
        let names: Vec<String> = (1..=4).map(|copy| format!("pad-{copy}.bin")).collect();
        let archive = sharing(&single, "pad.bin", &names);
        assert!(5 << 20 > u64::try_from(archive.len()).unwrap() * DEFLATE_MAX_EXPANSION);

        let bundle = ExtractedBundle::extract(&written(&input, &archive)).unwrap();

        assert_eq!(file_names(bundle.directory.path()), ["roads.dbf", "roads.shp"]);
    }

    #[test]
    fn a_layer_file_inflating_past_its_declared_size_fails_to_extract() {
        let input = TempDir::new().unwrap();
        let archive = declaring(&archive_bytes(&[("roads.shp", b"shapes"), ("roads.dbf", &blank_mebibytes(1))]), "roads.dbf", 16);

        let result = ExtractedBundle::extract(&written(&input, &archive));

        assert!(
            matches!(&result, Err(ShapefileIngestError::Io { path, .. }) if path.ends_with("roads.dbf")),
            "{:?}",
            result.err()
        );
    }
}
