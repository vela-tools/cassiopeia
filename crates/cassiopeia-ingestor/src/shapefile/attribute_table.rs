//! A layer's `.dbf` attribute table, read by record number in step with the layer's shapes.

use crate::shapefile::{decoded_fields::DecodedFields, error::ShapefileIngestError, stored_fields::StoredFields};
use dbase::{File as Table, RecordRef, encoding::DynEncoding};
use std::{
    fs::File,
    io::{BufReader, ErrorKind, Read},
    path::Path,
};

/// The most bytes a `.cpg` holds for the name of its code page: a longer file names none.
const CODE_PAGE_NAME_LIMIT: u16 = 1025;

/// A layer's `.dbf` attribute table.
///
/// Record `n` of the table holds the attributes of shape `n` of the `.shp`, so the two are paired by
/// number. A record marked deleted keeps its place in the table: its feature was deleted, and every
/// later feature still has its own record. Pairing shapes with the records left after skipping the
/// deleted ones would give each later shape the attributes of the feature after it.
#[derive(Debug)]
pub struct AttributeTable(Table<BufReader<File>>);

/// What the attribute table holds for one shape.
#[derive(Debug)]
pub enum FeatureAttributes {
    /// The feature's fields, as `dbase` decodes them and as the table stores them.
    Live {
        /// The fields as `dbase` decodes them.
        decoded: DecodedFields,
        /// The same fields as the table stores them.
        stored: StoredFields,
    },
    /// The record is marked deleted: the feature was deleted, and is not read, as GDAL does not read
    /// it either.
    Deleted,
}

impl AttributeTable {
    /// Opens the `.dbf` beside `shp_path`, decoding its text in the code page its `.cpg` names, or
    /// in the one the table's header marks when there is no `.cpg` or it names no code page `dbase`
    /// knows.
    ///
    /// # Errors
    ///
    /// Returns [`ShapefileIngestError::MissingDbf`] when the layer has no `.dbf`,
    /// [`ShapefileIngestError::Io`] when it cannot be opened, and
    /// [`ShapefileIngestError::Attributes`] when its header cannot be read or marks a code page
    /// `dbase` does not know.
    pub fn open(shp_path: &Path) -> Result<AttributeTable, ShapefileIngestError> {
        let dbf_path = shp_path.with_extension("dbf");
        let file = File::open(&dbf_path).map_err(|source| {
            if source.kind() == ErrorKind::NotFound {
                ShapefileIngestError::MissingDbf { layer: layer_label(shp_path) }
            } else {
                ShapefileIngestError::Io { source, path: dbf_path }
            }
        })?;
        let source = BufReader::new(file);
        let table = match declared_encoding(shp_path) {
            Some(encoding) => Table::open_with_encoding(source, encoding),
            None => Table::open(source),
        }?;
        Ok(AttributeTable(table))
    }

    /// What the table holds for shape `index`, or `None` when the table holds no record `index`.
    ///
    /// # Errors
    ///
    /// Returns [`ShapefileIngestError::Attributes`] when the record cannot be read.
    pub fn attributes(&mut self, index: usize) -> Option<Result<FeatureAttributes, ShapefileIngestError>> {
        self.0
            .record(index)
            .map(|mut record| read_attributes(&mut record).map_err(ShapefileIngestError::Attributes))
    }
}

/// Reads what `record` holds: nothing for a deleted record, and otherwise its fields twice, decoded
/// and as stored, both from the one copy of the record read into memory.
fn read_attributes(record: &mut RecordRef<'_, BufReader<File>>) -> Result<FeatureAttributes, dbase::Error> {
    if record.is_deleted()? {
        return Ok(FeatureAttributes::Deleted);
    }
    Ok(FeatureAttributes::Live {
        decoded: record.read_as()?,
        stored: record.read_as()?,
    })
}

/// The code page the `.cpg` beside `shp_path` names, such as `UTF-8` or `CP1250` as GDAL and QGIS
/// write them, when `dbase` knows it.
///
/// The name is read as the `shapefile` crate reads it: trimmed, without a byte order mark, and only
/// from a file of at most [`CODE_PAGE_NAME_LIMIT`] bytes. A `.cpg` that is missing, unreadable, or
/// longer names no code page.
fn declared_encoding(shp_path: &Path) -> Option<DynEncoding> {
    let mut name = String::new();
    File::open(shp_path.with_extension("cpg"))
        .ok()?
        .take(u64::from(CODE_PAGE_NAME_LIMIT) + 1)
        .read_to_string(&mut name)
        .ok()
        .filter(|length| *length <= usize::from(CODE_PAGE_NAME_LIMIT))?;
    DynEncoding::from_name(name.trim().trim_start_matches('\u{feff}'))
}

/// A human-readable label for a layer, used in error messages: its `.shp` basename without extension.
fn layer_label(shp_path: &Path) -> String {
    shp_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map_or_else(|| shp_path.display().to_string(), ToString::to_string)
}

#[cfg(test)]
mod tests {
    use crate::shapefile::{
        attribute_table::{AttributeTable, FeatureAttributes, declared_encoding},
        error::ShapefileIngestError,
        test_dbf::mark_record_deleted,
    };
    use dbase::{FieldName, FieldValue, Record, TableWriterBuilder};
    use pretty_assertions::assert_eq;
    use shapefile::{Point, ShapeWriter};
    use std::{
        fs,
        path::{Path, PathBuf},
    };
    use temp_dir::TempDir;

    /// Writes `stations.dbf` with one character field, `name`, holding `names` in order, and returns
    /// the path of the `.shp` it belongs to.
    fn write_table(dir: &Path, names: &[&str]) -> PathBuf {
        let mut writer = TableWriterBuilder::new()
            .add_character_field(FieldName::try_from("name").unwrap(), 20)
            .build_with_file_dest(dir.join("stations.dbf"))
            .unwrap();
        for name in names {
            let mut record = Record::default();
            record.insert("name".to_owned(), FieldValue::Character(Some((*name).to_owned())));
            writer.write_record(&record).unwrap();
        }
        drop(writer);
        dir.join("stations.shp")
    }

    /// The `name` a live record holds, or `None` for a deleted one.
    fn name(attributes: FeatureAttributes) -> Option<String> {
        let FeatureAttributes::Live { decoded, .. } = attributes else {
            return None;
        };
        let Some((field, FieldValue::Character(Some(text)))) = decoded.into_iter().next() else {
            panic!("expected the record's one field to hold a name");
        };
        assert!(field.eq_ignore_ascii_case("name"), "{field}");
        Some(text)
    }

    #[test]
    fn record_n_holds_the_attributes_of_shape_n_whatever_was_deleted_before_it() {
        let dir = TempDir::new().unwrap();
        let shp_path = write_table(dir.path(), &["Alpha", "Beta", "Gamma"]);
        mark_record_deleted(&dir.path().join("stations.dbf"), 1);
        let mut table = AttributeTable::open(&shp_path).unwrap();

        let names: Vec<Option<String>> = (0..3).map(|index| name(table.attributes(index).unwrap().unwrap())).collect();

        assert_eq!(names, [Some("Alpha".to_owned()), None, Some("Gamma".to_owned())]);
    }

    #[test]
    fn a_number_past_the_last_record_holds_nothing() {
        let dir = TempDir::new().unwrap();
        let shp_path = write_table(dir.path(), &["Alpha"]);
        let mut table = AttributeTable::open(&shp_path).unwrap();

        assert!(table.attributes(1).is_none());
    }

    #[test]
    fn a_layer_without_a_dbf_is_missing_it_and_named_by_its_layer() {
        let dir = TempDir::new().unwrap();
        let shp_path = dir.path().join("stations.shp");
        let mut shapes = ShapeWriter::from_path(&shp_path).unwrap();
        shapes.write_shape(&Point::new(14.5, 46.05)).unwrap();
        drop(shapes);

        let error = AttributeTable::open(&shp_path).unwrap_err();

        assert!(matches!(&error, ShapefileIngestError::MissingDbf { layer } if layer == "stations"), "{error:?}");
    }

    #[test]
    fn a_cpg_naming_no_code_page_leaves_the_table_to_its_header() {
        let dir = TempDir::new().unwrap();
        let shp_path = write_table(dir.path(), &["Alpha"]);
        fs::write(dir.path().join("stations.cpg"), "no such code page").unwrap();

        let mut table = AttributeTable::open(&shp_path).unwrap();

        assert_eq!(name(table.attributes(0).unwrap().unwrap()), Some("Alpha".to_owned()));
    }

    #[test]
    fn a_code_page_name_is_read_trimmed_and_without_a_byte_order_mark() {
        let dir = TempDir::new().unwrap();
        let shp_path = dir.path().join("stations.shp");
        fs::write(dir.path().join("stations.cpg"), "\u{feff}CP1250\r\n").unwrap();

        assert!(declared_encoding(&shp_path).is_some());
    }

    #[test]
    fn a_cpg_longer_than_any_code_page_name_names_none() {
        let dir = TempDir::new().unwrap();
        let shp_path = dir.path().join("stations.shp");
        fs::write(dir.path().join("stations.cpg"), format!("CP1250{}", " ".repeat(1100))).unwrap();

        assert!(declared_encoding(&shp_path).is_none());
    }

    #[test]
    fn a_layer_without_a_cpg_names_no_code_page() {
        let dir = TempDir::new().unwrap();

        assert!(declared_encoding(&dir.path().join("stations.shp")).is_none());
    }
}
