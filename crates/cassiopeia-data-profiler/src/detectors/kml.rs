use crate::{content::Content, detectors::Detector, profile::Profile};
use cassiopeia_common::format::DataFormat;
use mediatype::media_type;
use std::{
    io::{Cursor, Read},
    str,
};
use zip::ZipArchive;

/// How much of a zip archive's root document is inflated to look for the KML root element.
///
/// An XML declaration, any leading comments and the root start tag fit well within it. Inflating no
/// more than this keeps detection cheap whatever the document inflates to: bzip2 and zstd entries can
/// hold gigabytes in a few kilobytes of archive.
const KML_HEAD_BYTES: u64 = 64 * 1024;

/// Detects KML and KMZ by their KML root element and OGC namespace.
///
/// A zip archive is KMZ when the head of its root document, the first entry whose name ends in `.kml`,
/// is KML.
pub struct KmlDetector;

impl Detector for KmlDetector {
    fn detect(&self, content: &Content<'_>) -> Option<Profile> {
        let bytes = content.bytes();
        if is_kml(bytes) {
            return Some(Profile::new(DataFormat::Kml, media_type!(APPLICATION / vnd::GOOGLE_EARTH_KML + XML), 1.0));
        }

        // Only the root document is checked: it is the entry a KMZ reader reads, and entries may all
        // point at the same compressed data, so inflating the head of every `.kml` entry would let a
        // small archive listing thousands of them cost minutes.
        let mut archive = ZipArchive::new(Cursor::new(bytes)).ok()?;
        let root = (0..archive.len()).find(|&index| {
            // An entry whose name can't be decoded can't be the root document either.
            archive
                .name_for_index(index)
                .is_some_and(|name| name.is_ok_and(|name| name.to_ascii_lowercase().ends_with(".kml")))
        })?;
        let mut head = Vec::new();
        archive.by_index(root).ok()?.take(KML_HEAD_BYTES).read_to_end(&mut head).ok()?;
        head_is_kml(&head).then(|| Profile::new(DataFormat::Kmz, media_type!(APPLICATION / vnd::GOOGLE_EARTH_KMZ), 1.0))
    }
}

/// Whether the head of a zip entry is KML.
///
/// The head may end partway through a multi-byte UTF-8 sequence, which is no encoding error: only the
/// complete characters before it are searched.
fn head_is_kml(head: &[u8]) -> bool {
    match str::from_utf8(head) {
        Ok(_) => is_kml(head),
        Err(error) if error.error_len().is_none() => is_kml(&head[..error.valid_up_to()]),
        Err(_) => false,
    }
}

fn is_kml(bytes: &[u8]) -> bool {
    let Some(content) = str::from_utf8(bytes).ok() else {
        return false;
    };

    // The `<kml` root element paired with the OGC namespace uniquely marks KML.
    content.contains("<kml") && content.contains("opengis.net/kml")
}

#[cfg(test)]
mod tests {
    use crate::{
        content::Content,
        detectors::{
            Detector,
            kml::{KML_HEAD_BYTES, KmlDetector},
        },
    };
    use cassiopeia_common::format::DataFormat;
    use pretty_assertions::assert_eq;
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[test]
    fn kml_is_detected_by_its_root_element_and_ogc_namespace() {
        let bytes = br#"<?xml version="1.0"?><kml xmlns="http://www.opengis.net/kml/2.2"><Document/></kml>"#;
        let profile = KmlDetector.detect(&Content::new(bytes)).unwrap();
        assert_eq!(*profile.format(), DataFormat::Kml);
        assert_eq!(profile.mime_type().to_string(), "application/vnd.google-earth.kml+xml");
    }

    #[test]
    fn xml_without_the_kml_namespace_is_rejected() {
        assert!(KmlDetector.detect(&Content::new(br"<kml>no namespace</kml>")).is_none());
    }

    #[test]
    fn kmz_is_detected_by_a_valid_kml_entry() {
        let mut bytes = Cursor::new(Vec::new());
        {
            let mut archive = ZipWriter::new(&mut bytes);
            archive.start_file("doc.kml", SimpleFileOptions::default()).unwrap();
            archive.write_all(br#"<kml xmlns="http://www.opengis.net/kml/2.2"><Document/></kml>"#).unwrap();
            archive.finish().unwrap();
        }

        let profile = KmlDetector.detect(&Content::new(bytes.get_ref())).unwrap();
        assert_eq!(*profile.format(), DataFormat::Kmz);
        assert_eq!(profile.mime_type().to_string(), "application/vnd.google-earth.kmz");
    }

    const ROOT: &str = r#"<kml xmlns="http://www.opengis.net/kml/2.2"><Document><name>"#;

    fn kmz_with(kml: &str) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        let mut archive = ZipWriter::new(&mut bytes);
        archive.start_file("doc.kml", SimpleFileOptions::default()).unwrap();
        archive.write_all(kml.as_bytes()).unwrap();
        archive.finish().unwrap();
        bytes.into_inner()
    }

    fn head_length() -> usize {
        usize::try_from(KML_HEAD_BYTES).unwrap()
    }

    #[test]
    fn kmz_is_detected_from_the_head_of_a_kml_entry_longer_than_the_head() {
        let kml = format!("{ROOT}{}</name></Document></kml>", "a".repeat(4 * head_length()));

        let profile = KmlDetector.detect(&Content::new(&kmz_with(&kml))).unwrap();

        assert_eq!(*profile.format(), DataFormat::Kmz);
    }

    #[test]
    fn a_head_ending_partway_through_a_character_still_detects_kmz() {
        let filler = "a".repeat(head_length() - 1 - ROOT.len());
        let kml = format!("{ROOT}{filler}\u{e9}</name></Document></kml>");
        assert!(!kml.is_char_boundary(head_length()));

        let profile = KmlDetector.detect(&Content::new(&kmz_with(&kml))).unwrap();

        assert_eq!(*profile.format(), DataFormat::Kmz);
    }

    #[test]
    fn a_kml_entry_whose_root_element_lies_past_the_head_is_not_detected_as_kmz() {
        let kml = format!("<!--{}-->{ROOT}Late</name></Document></kml>", " ".repeat(head_length()));

        assert!(KmlDetector.detect(&Content::new(&kmz_with(&kml))).is_none());
    }

    #[test]
    fn kmz_is_detected_by_its_first_kml_entry_after_other_files() {
        let mut bytes = Cursor::new(Vec::new());
        let mut archive = ZipWriter::new(&mut bytes);
        archive.start_file("icon.png", SimpleFileOptions::default()).unwrap();
        archive.write_all(b"image").unwrap();
        archive.start_file("doc.kml", SimpleFileOptions::default()).unwrap();
        archive.write_all(format!("{ROOT}A</name></Document></kml>").as_bytes()).unwrap();
        archive.finish().unwrap();

        let profile = KmlDetector.detect(&Content::new(&bytes.into_inner())).unwrap();

        assert_eq!(*profile.format(), DataFormat::Kmz);
    }

    #[test]
    fn only_the_root_document_of_a_zip_archive_is_checked_for_kml() {
        let mut bytes = Cursor::new(Vec::new());
        let mut archive = ZipWriter::new(&mut bytes);
        archive.start_file("notes.kml", SimpleFileOptions::default()).unwrap();
        archive.write_all(b"not kml").unwrap();
        archive.start_file("doc.kml", SimpleFileOptions::default()).unwrap();
        archive.write_all(format!("{ROOT}A</name></Document></kml>").as_bytes()).unwrap();
        archive.finish().unwrap();

        assert!(KmlDetector.detect(&Content::new(&bytes.into_inner())).is_none());
    }
}
