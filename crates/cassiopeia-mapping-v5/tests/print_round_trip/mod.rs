//! The check every document a test loads goes through: printed as v5 text, it reads back as itself.

use cassiopeia_mapping::document::mapping_document::MappingDocument;
use cassiopeia_mapping_v5::{print::print, read::read};
use pretty_assertions::assert_eq;
use std::path::Path;

/// Asserts that `document` prints as v5 text that reads back as `document`, and that printing what
/// it reads back gives the same text.
pub fn assert_prints_back(document: &MappingDocument) {
    let printed = print(document).unwrap();
    let reread = read(&printed, Path::new("printed.json5")).unwrap_or_else(|error| panic!("{error}: {printed}"));

    assert_eq!(&reread, document, "{printed}");
    assert_eq!(print(&reread).unwrap(), printed);
}
