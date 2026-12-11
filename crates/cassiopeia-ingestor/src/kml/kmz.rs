use crate::kml::error::KmlIngestError;
use std::io::{Read, Seek, SeekFrom};
use zip::{ZipArchive, read::ZipFile, result::ZipError};

/// How many times its archive's length a KMZ root document may inflate to.
///
/// Deflate shrinks KML by far less than this, but bzip2 and zstd, which zip archives may also use,
/// shrink a run of one repeated byte by up to a million times, so a few kilobytes of archive can
/// otherwise hold gigabytes of KML.
const MAX_INFLATION: u64 = 100;

/// The size a root document may always inflate to, whatever its archive's length, so that a small
/// archive of unusually repetitive KML is still read.
const INFLATION_ALLOWANCE: u64 = 1 << 20;

/// A KMZ archive, opened to read its root KML document.
pub struct KmzArchive<R> {
    archive: ZipArchive<R>,
    /// The most bytes the root document may inflate to.
    inflation_limit: u64,
}

impl<R: Read + Seek> KmzArchive<R> {
    /// Opens a KMZ archive from a reader over all of its bytes.
    ///
    /// # Errors
    ///
    /// Returns [`KmlIngestError::Zip`] when the archive's length cannot be read or it is not a
    /// readable zip archive.
    pub fn open(mut reader: R) -> Result<KmzArchive<R>, KmlIngestError> {
        let length = reader.seek(SeekFrom::End(0)).map_err(ZipError::Io)?;
        Ok(KmzArchive {
            archive: ZipArchive::new(reader)?,
            inflation_limit: length.saturating_mul(MAX_INFLATION).max(INFLATION_ALLOWANCE),
        })
    }

    /// Opens the root KML document for reading.
    ///
    /// The root document is the first entry whose name ends in `.kml`, in any ASCII case: Google
    /// Earth reads that entry whatever its name, and KMZ archives in the wild rely on it. Each call
    /// opens the entry afresh, so the document can be read more than once. The entry is returned as
    /// a reader so that it is parsed as it inflates, and nothing is reserved from the uncompressed
    /// size the archive declares for it. That size bounds the entry all the same: the zip reader
    /// fails an entry once it inflates past its declared size, so refusing a declared size over the
    /// archive's inflation limit bounds how much the entry can inflate to.
    ///
    /// # Errors
    ///
    /// Returns [`KmlIngestError::Zip`] when an entry name cannot be decoded or the root document
    /// cannot be opened, [`KmlIngestError::NoRootDocument`] when no entry name ends in `.kml`, and
    /// [`KmlIngestError::InflatesPastLimit`] when the root document declares more bytes than the
    /// archive may inflate to.
    pub fn root_document(&mut self) -> Result<ZipFile<'_, R>, KmlIngestError> {
        let index = self
            .archive
            .file_names()
            .enumerate()
            .find_map(|(index, name)| name.map(|name| is_kml_name(&name).then_some(index)).transpose())
            .transpose()?
            .ok_or(KmlIngestError::NoRootDocument)?;
        let document = self.archive.by_index(index)?;
        if document.size() > self.inflation_limit {
            return Err(KmlIngestError::InflatesPastLimit {
                declared: document.size(),
                limit: self.inflation_limit,
            });
        }
        Ok(document)
    }
}

fn is_kml_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("kml"))
}

#[cfg(test)]
mod tests {
    use crate::kml::{error::KmlIngestError, kmz::KmzArchive};
    use pretty_assertions::assert_eq;
    use std::io::{Cursor, Read, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    const KML: &str = r#"<kml xmlns="http://www.opengis.net/kml/2.2"><Document><name>Station A</name></Document></kml>"#;

    fn archive_bytes(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, contents) in entries {
            writer.start_file(*name, SimpleFileOptions::default()).unwrap();
            writer.write_all(contents.as_bytes()).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    fn open(bytes: Vec<u8>) -> KmzArchive<Cursor<Vec<u8>>> {
        KmzArchive::open(Cursor::new(bytes)).unwrap()
    }

    fn read_root_document(archive: &mut KmzArchive<Cursor<Vec<u8>>>) -> String {
        let mut text = String::new();
        archive.root_document().unwrap().read_to_string(&mut text).unwrap();
        text
    }

    fn root_document_text(entries: &[(&str, &str)]) -> String {
        read_root_document(&mut open(archive_bytes(entries)))
    }

    /// A KML document holding `padding` bytes of spaces, which deflate shrinks about a thousandfold.
    fn padded_kml(padding: usize) -> String {
        format!(
            r#"<kml xmlns="http://www.opengis.net/kml/2.2"><Document>{}</Document></kml>"#,
            " ".repeat(padding)
        )
    }

    /// Builds a KMZ archive holding `contents` as one stored `doc.kml` entry with its true CRC, whose
    /// zip64 extra field declares `declared_size` uncompressed bytes in both the local header and the
    /// central directory.
    fn archive_declaring(contents: &str, declared_size: u64) -> Vec<u8> {
        const NAME: &[u8] = b"doc.kml";
        let data = contents.as_bytes();
        let stored_size = u64::try_from(data.len()).unwrap();
        // Zip64 extended information (PKWARE APPNOTE 4.5.3): the uncompressed size, then the
        // compressed size.
        let zip64 = [
            &0x0001_u16.to_le_bytes()[..],
            &16_u16.to_le_bytes(),
            &declared_size.to_le_bytes(),
            &stored_size.to_le_bytes(),
        ]
        .concat();
        // Both headers share these: version 4.5 needed for zip64, no flags, stored, 1980-01-01, the
        // CRC, both 32-bit sizes saturated so that readers take the zip64 ones, then the name and
        // extra field lengths.
        let shared = [
            &45_u16.to_le_bytes()[..],
            &0_u16.to_le_bytes(),
            &0_u16.to_le_bytes(),
            &0_u16.to_le_bytes(),
            &0x21_u16.to_le_bytes(),
            &crc32fast::hash(data).to_le_bytes(),
            &u32::MAX.to_le_bytes(),
            &u32::MAX.to_le_bytes(),
            &u16::try_from(NAME.len()).unwrap().to_le_bytes(),
            &u16::try_from(zip64.len()).unwrap().to_le_bytes(),
        ]
        .concat();
        let local = [&0x0403_4b50_u32.to_le_bytes()[..], &shared, NAME, &zip64, data].concat();
        // The version made by, the shared fields, then zero for the comment length, disk number,
        // internal and external attributes, and local header offset.
        let central = [&0x0201_4b50_u32.to_le_bytes()[..], &45_u16.to_le_bytes(), &shared, &[0_u8; 14], NAME, &zip64].concat();
        let end = [
            &0x0605_4b50_u32.to_le_bytes()[..],
            &0_u16.to_le_bytes(),
            &0_u16.to_le_bytes(),
            &1_u16.to_le_bytes(),
            &1_u16.to_le_bytes(),
            &u32::try_from(central.len()).unwrap().to_le_bytes(),
            &u32::try_from(local.len()).unwrap().to_le_bytes(),
            &0_u16.to_le_bytes(),
        ]
        .concat();
        [local, central, end].concat()
    }

    #[test]
    fn the_first_entry_ending_in_kml_is_the_root_document() {
        let text = root_document_text(&[("icon.png", "image"), ("doc.kml", "first"), ("extra.kml", "second")]);

        assert_eq!(text, "first");
    }

    #[test]
    fn the_kml_extension_is_matched_in_any_ascii_case() {
        let text = root_document_text(&[("readme.txt", "notes"), ("Doc.KML", "upper")]);

        assert_eq!(text, "upper");
    }

    #[test]
    fn a_kml_entry_inside_a_folder_can_be_the_root_document() {
        let text = root_document_text(&[("files/doc.kml", "nested")]);

        assert_eq!(text, "nested");
    }

    #[test]
    fn an_archive_without_an_entry_ending_in_kml_has_no_root_document() {
        let mut archive = open(archive_bytes(&[("readme.txt", "notes"), ("doc.kml.bak", "backup"), ("kml", "bare")]));

        assert!(matches!(archive.root_document(), Err(KmlIngestError::NoRootDocument)));
    }

    #[test]
    fn a_root_document_declaring_a_petabyte_is_refused_before_it_is_read() {
        let mut archive = open(archive_declaring(KML, 1 << 50));

        assert!(matches!(
            archive.root_document(),
            Err(KmlIngestError::InflatesPastLimit { declared, limit }) if declared == 1 << 50 && limit == 1 << 20
        ));
    }

    #[test]
    fn a_root_document_inflating_past_its_declared_size_fails_to_read() {
        let mut archive = open(archive_declaring(KML, 16));
        let mut text = String::new();

        assert!(archive.root_document().unwrap().read_to_string(&mut text).is_err());
    }

    #[test]
    fn a_small_archive_may_inflate_more_than_a_hundredfold_within_the_allowance() {
        let kml = padded_kml(512 << 10);
        let bytes = archive_bytes(&[("doc.kml", &kml)]);
        assert!(kml.len() > bytes.len() * 100);
        let mut archive = open(bytes);
        let mut text = String::new();

        archive.root_document().unwrap().read_to_string(&mut text).unwrap();

        assert_eq!(text, kml);
    }

    #[test]
    fn an_archive_inflating_more_than_a_hundredfold_past_the_allowance_is_refused() {
        let kml = padded_kml(4 << 20);
        let bytes = archive_bytes(&[("doc.kml", &kml)]);
        let limit = u64::try_from(bytes.len() * 100).unwrap().max(1 << 20);
        let mut archive = open(bytes);

        assert!(matches!(
            archive.root_document(),
            Err(KmlIngestError::InflatesPastLimit { declared, limit: refused_at })
                if declared == u64::try_from(kml.len()).unwrap() && refused_at == limit
        ));
    }

    #[test]
    fn the_root_document_reads_whole_again_after_it_was_read() {
        let mut archive = open(archive_bytes(&[("doc.kml", "document")]));

        let first = read_root_document(&mut archive);
        let second = read_root_document(&mut archive);

        assert_eq!((first.as_str(), second.as_str()), ("document", "document"));
    }
}
