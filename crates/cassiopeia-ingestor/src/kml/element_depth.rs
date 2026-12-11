use crate::kml::error::KmlIngestError;
use ::kml::Error as KmlError;
use kml_quick_xml::{Reader, events::Event};
use std::io::BufRead;

/// The deepest the elements of a KML document may nest, its `kml` root element counting as one.
///
/// The `kml` crate parses `Document`, `Folder` and `MultiGeometry` elements, and elements it does
/// not know, by recursion, and the placemarks are collected from the parsed folders by recursion too.
/// A `Folder` level takes several kilobytes of stack in an optimised build and tens of kilobytes in
/// an unoptimised one, so the document is parsed on a stack sized for this depth. Placemarks in real
/// documents sit a few folders deep.
pub const MAX_ELEMENT_DEPTH: usize = 64;

/// Reads `document` to its end and refuses it when its elements nest deeper than
/// [`MAX_ELEMENT_DEPTH`].
///
/// The document is read with the `quick-xml` release the `kml` crate parses with, so this check sees
/// exactly the elements the parse sees and refuses no document the parse would read for any other
/// reason than its depth. A tokenizer error is returned as the [`KmlError`] the parse would have
/// returned for it, a conversion that compiles only while the two releases are the same.
///
/// # Errors
///
/// Returns [`KmlIngestError::NestedTooDeep`] when an element nests deeper than
/// [`MAX_ELEMENT_DEPTH`], and [`KmlIngestError::Read`] when the document cannot be read or is not
/// well-formed XML.
pub fn check_element_depth<B: BufRead>(document: B) -> Result<(), KmlIngestError> {
    let mut reader = Reader::from_reader(document);
    let mut buffer = Vec::new();
    let mut depth = 0_usize;
    loop {
        match reader.read_event_into(&mut buffer).map_err(KmlError::from)? {
            Event::Start(_) => {
                depth += 1;
                refuse_past_limit(depth)?;
            }
            Event::Empty(_) => refuse_past_limit(depth + 1)?,
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::Text(_) | Event::CData(_) | Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) | Event::GeneralRef(_) => {}
            Event::Eof => return Ok(()),
        }
        buffer.clear();
    }
}

/// Refuses an element nested `depth` deep when that is deeper than [`MAX_ELEMENT_DEPTH`].
const fn refuse_past_limit(depth: usize) -> Result<(), KmlIngestError> {
    if depth > MAX_ELEMENT_DEPTH {
        Err(KmlIngestError::NestedTooDeep { limit: MAX_ELEMENT_DEPTH })
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::kml::{
        element_depth::{MAX_ELEMENT_DEPTH, check_element_depth},
        error::KmlIngestError,
    };
    use ::kml::Error as KmlError;

    /// A KML document whose `kml` and `Document` elements hold `folders` nested folders around
    /// `innermost`.
    fn nested_folders(folders: usize, innermost: &str) -> Vec<u8> {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><kml xmlns="http://www.opengis.net/kml/2.2"><Document>{}{innermost}{}</Document></kml>"#,
            "<Folder>".repeat(folders),
            "</Folder>".repeat(folders)
        )
        .into_bytes()
    }

    #[test]
    fn elements_nested_to_the_limit_pass() {
        assert!(check_element_depth(nested_folders(MAX_ELEMENT_DEPTH - 2, "").as_slice()).is_ok());
    }

    #[test]
    fn an_element_opened_one_level_past_the_limit_is_refused() {
        assert!(matches!(
            check_element_depth(nested_folders(MAX_ELEMENT_DEPTH - 1, "").as_slice()),
            Err(KmlIngestError::NestedTooDeep { limit: MAX_ELEMENT_DEPTH })
        ));
    }

    #[test]
    fn an_empty_element_one_level_past_the_limit_is_refused() {
        assert!(matches!(
            check_element_depth(nested_folders(MAX_ELEMENT_DEPTH - 2, "<Folder/>").as_slice()),
            Err(KmlIngestError::NestedTooDeep { limit: MAX_ELEMENT_DEPTH })
        ));
    }

    #[test]
    fn closed_elements_do_not_count_towards_the_depth_of_their_siblings() {
        let siblings = nested_folders(1, &"<Folder><name>A</name></Folder>".repeat(MAX_ELEMENT_DEPTH * 2));

        assert!(check_element_depth(siblings.as_slice()).is_ok());
    }

    #[test]
    fn a_document_that_is_not_utf_8_passes_as_the_kml_crate_reads_it() {
        let latin1 = b"<kml xmlns=\"http://www.opengis.net/kml/2.2\"><Document><name>Caf\xe9</name></Document></kml>";

        assert!(check_element_depth(latin1.as_slice()).is_ok());
    }

    #[test]
    fn a_mismatched_end_tag_is_refused_as_malformed_xml() {
        let malformed = b"<kml xmlns=\"http://www.opengis.net/kml/2.2\"><Document></Folder></kml>";

        assert!(matches!(
            check_element_depth(malformed.as_slice()),
            Err(KmlIngestError::Read(KmlError::MalformedXml(_)))
        ));
    }
}
