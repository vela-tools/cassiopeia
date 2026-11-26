use getset::Getters;
use std::path::PathBuf;

/// A mapping the wizard built, printed as mapping format v5 text and read back as the model it was
/// printed from, ready to be written under its file name.
#[derive(Debug, Clone, PartialEq, Eq, Getters)]
#[getset(get = "pub")]
pub struct PrintedMapping {
    /// The name of the file the mapping is written to, the model's type followed by `.json5`.
    file_name: PathBuf,
    /// The mapping format v5 text.
    text: String,
}

impl PrintedMapping {
    /// The mapping `text`, written to `file_name`.
    #[must_use]
    pub const fn new(file_name: PathBuf, text: String) -> PrintedMapping {
        PrintedMapping { file_name, text }
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::printed_mapping::PrintedMapping;
    use pretty_assertions::assert_eq;
    use std::path::{Path, PathBuf};

    #[test]
    fn a_printed_mapping_holds_its_file_name_and_text() {
        let printed = PrintedMapping::new(PathBuf::from("Sensor.json5"), "{}\n".to_owned());

        assert_eq!(printed.file_name(), Path::new("Sensor.json5"));
        assert_eq!(printed.text(), "{}\n");
    }
}
