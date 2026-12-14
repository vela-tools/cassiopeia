use crate::{
    error::IngestorError,
    ingestor::Ingestor,
    record_batches::RecordBatches,
    shapefile::{
        attribute_table::{AttributeTable, FeatureAttributes},
        crs_source::read_source_crs,
        error::ShapefileIngestError,
        layer::{Layer, ShapefileSource},
        record::{shape_and_record_to_record, shape_geometry},
        unprojected_layer::UnprojectedLayer,
    },
};
use cassiopeia_common::{channel::ChannelSender, input::Input, signal::Signal};
use cassiopeia_ir::{
    payload::{CollectedPayload, ProfiledPayload},
    record::Record,
};
use parking_lot::Mutex;
use shapefile::{Shape, ShapeReader};
use std::sync::Arc;

/// Ingestor for ESRI Shapefiles, in either carrier: a bare local `.shp` (its `.dbf`/`.shx`/`.prj`/
/// `.cpg` companions resolved from the same directory) or a `.zip` bundle of the companion set.
///
/// Each feature becomes a record with the same shape as `GeoJSON`/KML: a `properties` object plus a
/// `geometry` `GeoJSON` value reprojected onto EPSG:4326. A bundle holding several `.shp` layers routes
/// each layer to its own collection, keyed by the layer basename, exactly like KML folders or workbook
/// sheets; a lone layer carries no collection.
///
/// A layer without a `.prj` is read as EPSG:4326 and recorded among the
/// [`unprojected layers`](ShapefileIngestor::unprojected_layers).
#[derive(Debug)]
pub struct ShapefileIngestor {
    /// The carrier to read, until the ingest takes it.
    carrier: Option<ShapefileSource>,
    /// The input the file was collected from.
    source: Input,
    batch_size: usize,
    /// The layers without a `.prj` found so far, shared with whoever reports them once the ingest has
    /// run.
    unprojected: Arc<Mutex<Vec<UnprojectedLayer>>>,
}

impl ShapefileIngestor {
    /// Creates a shapefile ingestor from a profiled payload.
    ///
    /// The carrier (bare `.shp` vs zip bundle) is decided from the collected file's leading bytes, not
    /// its declared format, so a remote `.zip` downloaded under a `.shp` name still ingests correctly.
    ///
    /// # Errors
    ///
    /// Returns [`IngestorError`] when the payload is an in-memory byte buffer rather than a file, or the
    /// file cannot be opened or classified.
    pub fn from_payload(payload: ProfiledPayload, batch_size: usize) -> Result<ShapefileIngestor, IngestorError> {
        let (path, source) = match payload.into_payload() {
            CollectedPayload::File(file) => file.into_path_and_source(),
            CollectedPayload::Bytes(_) => return Err(ShapefileIngestError::RequiresFile.into()),
        };

        let carrier = ShapefileSource::from_path(path)?;
        Ok(ShapefileIngestor {
            carrier: Some(carrier),
            source,
            batch_size,
            unprojected: Arc::default(),
        })
    }

    /// The input the file was collected from: the file itself, or the URL a downloaded file was
    /// fetched from, which stays the same from one run to the next where the downloaded copy's path
    /// does not.
    #[must_use]
    pub const fn source(&self) -> &Input {
        &self.source
    }

    /// The layers without a `.prj`, whose coordinates were taken as EPSG:4326, in reading order,
    /// filled in as the source is read: complete once [`Ingestor::ingest`] has returned.
    #[must_use]
    pub fn unprojected_layers(&self) -> Arc<Mutex<Vec<UnprojectedLayer>>> {
        Arc::clone(&self.unprojected)
    }
}

impl Ingestor for ShapefileIngestor {
    fn ingest(mut self: Box<Self>, sender: ChannelSender<Signal<Vec<Record>, IngestorError>>) -> Result<(), IngestorError> {
        let carrier = self.carrier.take().ok_or(IngestorError::CannotBeStreamedTwice)?;
        // The extraction directory (for a zip bundle) is bound for the whole read: its `Drop` deletes
        // the extracted members, so it must outlive every layer's reader.
        let discovered = carrier.discover()?;
        let _extraction = discovered.extraction;

        let mut batches = RecordBatches::new(&sender, self.batch_size);
        for layer in discovered.layers {
            ingest_layer(&layer, &self.unprojected, &mut batches)?;
        }
        batches.finish()
    }
}

/// Reads one layer's features into the batches shared by every layer of the bundle, recording the
/// layer in `unprojected` when it has no `.prj` and gave a geometry.
///
/// Shape `n` of the `.shp` takes its attributes from record `n` of the `.dbf`. A feature whose record
/// is marked deleted is left out, and a `.dbf` with fewer records than the `.shp` has shapes ends the
/// layer at its last record.
fn ingest_layer(layer: &Layer, unprojected: &Mutex<Vec<UnprojectedLayer>>, batches: &mut RecordBatches<'_>) -> Result<(), IngestorError> {
    let crs = read_source_crs(&layer.shp_path)?;
    let mut shapes = ShapeReader::from_path(&layer.shp_path).map_err(ShapefileIngestError::Read)?;
    let mut table = AttributeTable::open(&layer.shp_path)?;
    let mut gave_geometry = false;
    for (index, shape) in shapes.iter_shapes_as::<Shape>().enumerate() {
        let shape = shape.map_err(ShapefileIngestError::Read)?;
        let Some(attributes) = table.attributes(index) else {
            break;
        };
        match attributes? {
            FeatureAttributes::Live { decoded, stored } => {
                let geometry = shape_geometry(shape, crs.as_ref())?;
                gave_geometry |= geometry.is_some();
                batches.push(shape_and_record_to_record(geometry, decoded, stored, layer.collection.clone()))?;
            }
            FeatureAttributes::Deleted => {}
        }
    }

    // A layer that gave no geometry, such as an empty one, took no coordinates as EPSG:4326.
    if crs.is_none() && gave_geometry {
        unprojected.lock().push(UnprojectedLayer {
            // The report outlives the layer, whose collection its records carry too.
            collection: layer.collection.clone(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{
        error::IngestorError,
        ingestor::Ingestor,
        shapefile::{error::ShapefileIngestError, ingestor::ShapefileIngestor, test_dbf::mark_record_deleted, unprojected_layer::UnprojectedLayer},
    };
    use cassiopeia_common::{channel::ChannelSender, collection::CollectionName, format::DataFormat, input::Input, signal::Signal};
    use cassiopeia_data_profiler::profile::Profile;
    use cassiopeia_encoding_detection::encoding_hint::EncodingHint;
    use cassiopeia_ir::{
        payload::{BytesPayload, CollectedPayload, FilePayload, ProfiledPayload},
        record::Record,
    };
    use dbase::{Date, FieldName, FieldValue, Record as DbaseRecord, TableWriterBuilder, yore::code_pages};
    use mediatype::media_type;
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};
    use shapefile::{Point as ShpPoint, ShapeWriter, Writer};
    use std::{
        collections::HashMap,
        fs,
        io::{Cursor, Read, Write},
        mem,
        path::{Path, PathBuf},
        sync::{Arc, mpsc::sync_channel},
        thread,
    };
    use temp_dir::TempDir;
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

    /// A plain GEOGCS WGS84 definition: coordinates written under it need no reprojection.
    const WGS84_WKT: &str =
        r#"GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563]],PRIMEM["Greenwich",0],UNIT["degree",0.0174532925199433]]"#;

    /// EPSG:3857 (Web Mercator). At the equator easting is `a * lon` regardless of ellipsoid, so an
    /// easting of 1113194.9079 m at northing 0 reprojects to lon 10, lat 0.
    const WEB_MERCATOR_WKT: &str = r#"PROJCS["WGS 84 / Pseudo-Mercator",GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563]],PRIMEM["Greenwich",0],UNIT["degree",0.0174532925199433]],PROJECTION["Mercator_1SP"],PARAMETER["central_meridian",0],PARAMETER["scale_factor",1],PARAMETER["false_easting",0],PARAMETER["false_northing",0],UNIT["metre",1]]"#;

    /// One field of a hand-built `.dbf` holding one record: its name, its dBase type letter, its width
    /// and decimal count, and the text the record stores in it.
    struct DbfField {
        name: &'static str,
        kind: u8,
        width: u8,
        decimals: u8,
        text: &'static str,
    }

    /// The fields of the one record the numbers layer stores. GDAL writes an integer column as an `N`
    /// field without decimals and a real column as an `N` field with them, and writes no `F` field.
    const NUMBER_FIELDS: [DbfField; 7] = [
        DbfField {
            name: "ID",
            kind: b'N',
            width: 9,
            decimals: 0,
            text: "1",
        },
        DbfField {
            name: "NEGATIVE",
            kind: b'N',
            width: 9,
            decimals: 0,
            text: "-42",
        },
        DbfField {
            name: "OSM_ID",
            kind: b'N',
            width: 18,
            decimals: 0,
            text: "9007199254740993",
        },
        DbfField {
            name: "SHARE",
            kind: b'N',
            width: 10,
            decimals: 2,
            text: "2.50",
        },
        DbfField {
            name: "LATITUDE",
            kind: b'F',
            width: 19,
            decimals: 11,
            text: "46.05690000000",
        },
        DbfField {
            name: "HUGE",
            kind: b'N',
            width: 20,
            decimals: 0,
            text: "99999999999999999999",
        },
        DbfField {
            name: "EMPTY",
            kind: b'N',
            width: 9,
            decimals: 0,
            text: "",
        },
    ];

    /// One point feature: its coordinates plus a name and a numeric attribute.
    struct Feature<'a> {
        x: f64,
        y: f64,
        name: &'a str,
        value: f64,
    }

    /// Writes a point layer (`.shp`/`.shx`/`.dbf`) with a fixed attribute schema and, optionally, a
    /// `.prj` sibling. Attribute fields exercise the character, numeric, logical, and date kinds.
    fn write_point_layer(dir: &Path, stem: &str, prj: Option<&str>, features: &[Feature]) {
        let table = TableWriterBuilder::new()
            .add_character_field(FieldName::try_from("name").unwrap(), 50)
            .add_numeric_field(FieldName::try_from("value").unwrap(), 19, 6)
            .add_logical_field(FieldName::try_from("active").unwrap())
            .add_date_field(FieldName::try_from("day").unwrap())
            .build_table_info();
        let mut writer = Writer::from_path_with_info(dir.join(format!("{stem}.shp")), table).unwrap();
        for feature in features {
            let mut record = DbaseRecord::default();
            record.insert("name".to_string(), FieldValue::Character(Some(feature.name.to_string())));
            record.insert("value".to_string(), FieldValue::Numeric(Some(feature.value)));
            record.insert("active".to_string(), FieldValue::Logical(Some(true)));
            // dbase::Date::new takes (day, month, year).
            record.insert("day".to_string(), FieldValue::Date(Some(Date::new(3, 6, 2026).unwrap())));
            writer.write_shape_and_record(&ShpPoint::new(feature.x, feature.y), &record).unwrap();
        }
        drop(writer);
        if let Some(prj) = prj {
            fs::write(dir.join(format!("{stem}.prj")), prj).unwrap();
        }
    }

    /// The bytes of a dBase III table holding one record, which stores each field's text right-aligned
    /// in the field, as dBase writes a number.
    ///
    /// Built by hand because `dbase` writes a number from an `f64`, which cannot hold every text under
    /// test, and cannot write an `F` field's text at all.
    fn dbf_with_one_record(fields: &[DbfField]) -> Vec<u8> {
        let header_length = u16::try_from(32 + 32 * fields.len() + 1).unwrap();
        let record_length = u16::try_from(1 + fields.iter().map(|field| usize::from(field.width)).sum::<usize>()).unwrap();
        // Version 0x03 (dBase III without memo), last updated 2026-12-10, one record.
        let mut bytes = vec![0x03, 126, 12, 10];
        bytes.extend_from_slice(&1_u32.to_le_bytes());
        bytes.extend_from_slice(&header_length.to_le_bytes());
        bytes.extend_from_slice(&record_length.to_le_bytes());
        bytes.extend_from_slice(&[0; 20]);
        for field in fields {
            let mut name = [0; 11];
            name[..field.name.len()].copy_from_slice(field.name.as_bytes());
            bytes.extend_from_slice(&name);
            bytes.push(field.kind);
            bytes.extend_from_slice(&[0; 4]);
            bytes.push(field.width);
            bytes.push(field.decimals);
            bytes.extend_from_slice(&[0; 14]);
        }
        bytes.push(0x0D);
        // The deletion flag of a record that is not deleted.
        bytes.push(b' ');
        for field in fields {
            bytes.extend_from_slice(format!("{:>width$}", field.text, width = usize::from(field.width)).as_bytes());
        }
        bytes.push(0x1A);
        bytes
    }

    /// Writes a one-point layer whose `.dbf` holds the one record of [`NUMBER_FIELDS`], and returns
    /// the path of its `.shp`.
    fn write_numbers_layer(dir: &Path) -> PathBuf {
        let shp_path = dir.join("numbers.shp");
        let mut shapes = ShapeWriter::from_path(&shp_path).unwrap();
        shapes.write_shape(&ShpPoint::new(14.5058, 46.0569)).unwrap();
        drop(shapes);
        fs::write(dir.join("numbers.dbf"), dbf_with_one_record(&NUMBER_FIELDS)).unwrap();
        shp_path
    }

    /// The properties of the one record the numbers layer reads as.
    fn numbers_properties() -> Map<String, Value> {
        let dir = TempDir::new().unwrap();
        let records = ingest(bare_payload(&write_numbers_layer(dir.path()))).unwrap();
        let [record] = <[Record; 1]>::try_from(records).unwrap();
        match record.into_data().remove("properties") {
            Some(Value::Object(properties)) => properties,
            other => panic!("expected a properties object, got {other:?}"),
        }
    }

    /// Builds a profiled payload pointing at a bare `.shp` on disk.
    fn bare_payload(shp_path: &Path) -> ProfiledPayload {
        ProfiledPayload::new(
            CollectedPayload::File(FilePayload::local(shp_path.to_path_buf(), Some(DataFormat::Shapefile), EncodingHint::NONE)),
            Profile::new(DataFormat::Shapefile, media_type!(APPLICATION / OCTET_STREAM), 1.0),
        )
    }

    /// Zips every file in `dir` (flat, by basename) and writes the archive, returning a payload for it.
    fn zip_payload(dir: &Path, archive_path: &Path) -> ProfiledPayload {
        let mut archive = ZipWriter::new(fs::File::create(archive_path).unwrap());
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path == archive_path {
                continue;
            }
            let name = path.file_name().unwrap().to_str().unwrap().to_string();
            archive.start_file(name, SimpleFileOptions::default()).unwrap();
            let mut bytes = Vec::new();
            fs::File::open(&path).unwrap().read_to_end(&mut bytes).unwrap();
            archive.write_all(&bytes).unwrap();
        }
        archive.finish().unwrap();
        ProfiledPayload::new(
            CollectedPayload::File(FilePayload::local(archive_path.to_path_buf(), Some(DataFormat::Shapefile), EncodingHint::NONE)),
            Profile::new(DataFormat::Shapefile, media_type!(APPLICATION / OCTET_STREAM), 1.0),
        )
    }

    fn ingest(payload: ProfiledPayload) -> Result<Vec<Record>, IngestorError> {
        run(ShapefileIngestor::from_payload(payload, 4)?)
    }

    /// Ingests `payload`, returning its records and the layers without a `.prj` the ingest recorded.
    fn ingest_unprojected(payload: ProfiledPayload) -> (Vec<Record>, Vec<UnprojectedLayer>) {
        let ingestor = ShapefileIngestor::from_payload(payload, 4).unwrap();
        let unprojected = ingestor.unprojected_layers();
        let records = run(ingestor).unwrap();
        let layers = mem::take(&mut *unprojected.lock());
        (records, layers)
    }

    fn run(ingestor: ShapefileIngestor) -> Result<Vec<Record>, IngestorError> {
        let (tx, rx) = sync_channel(8);
        let handle = thread::spawn(move || Box::new(ingestor).ingest(ChannelSender::bounded(tx)));
        let records: Vec<Record> = rx
            .iter()
            .flat_map(|signal| match signal {
                Signal::Data(records) => records,
                Signal::Start | Signal::Stop | Signal::Meta(_) | Signal::Error(_) => panic!("expected a data signal"),
            })
            .collect();
        handle.join().unwrap()?;
        Ok(records)
    }

    /// Looks a property up case-insensitively, since dBase stores field names upper-cased.
    fn property<'a>(properties: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
        properties.iter().find(|(name, _)| name.eq_ignore_ascii_case(key)).map(|(_, value)| value)
    }

    fn properties(record: &Record) -> &Map<String, Value> {
        record.data().get("properties").and_then(Value::as_object).unwrap()
    }

    fn coordinates(record: &Record) -> (f64, f64) {
        let geometry = record.data().get("geometry").and_then(Value::as_object).unwrap();
        assert_eq!(geometry.get("type").and_then(Value::as_str), Some("Point"));
        let coords = geometry.get("coordinates").and_then(Value::as_array).unwrap();
        (coords[0].as_f64().unwrap(), coords[1].as_f64().unwrap())
    }

    fn sample(dir: &Path, stem: &str, prj: Option<&str>) {
        write_point_layer(
            dir,
            stem,
            prj,
            &[
                Feature {
                    x: 14.5,
                    y: 46.05,
                    name: "Alpha",
                    value: 1.5,
                },
                Feature {
                    x: 15.0,
                    y: 46.10,
                    name: "Beta",
                    value: 2.5,
                },
                Feature {
                    x: 15.5,
                    y: 46.15,
                    name: "Gamma",
                    value: 3.5,
                },
            ],
        );
    }

    #[test]
    fn a_bare_point_layer_yields_one_record_per_feature_with_no_collection() {
        let dir = TempDir::new().unwrap();
        sample(dir.path(), "stations", Some(WGS84_WKT));
        let records = ingest(bare_payload(&dir.path().join("stations.shp"))).unwrap();

        assert_eq!(records.len(), 3);
        for record in &records {
            assert_eq!(record.collection(), &None);
            assert!(record.data().contains_key("properties"));
            assert!(record.data().contains_key("geometry"));
        }
    }

    #[test]
    fn dbf_field_kinds_map_to_their_json_types() {
        let dir = TempDir::new().unwrap();
        sample(dir.path(), "stations", Some(WGS84_WKT));
        let records = ingest(bare_payload(&dir.path().join("stations.shp"))).unwrap();

        let properties = properties(&records[0]);
        assert_eq!(property(properties, "name").and_then(Value::as_str), Some("Alpha"));
        assert_eq!(property(properties, "value").and_then(Value::as_f64), Some(1.5));
        assert_eq!(property(properties, "active").and_then(Value::as_bool), Some(true));
        assert_eq!(property(properties, "day").and_then(Value::as_str), Some("2026-06-03"));
    }

    #[test]
    fn a_projected_layer_is_reprojected_to_wgs84_lon_lat() {
        let dir = TempDir::new().unwrap();
        write_point_layer(
            dir.path(),
            "mercator",
            Some(WEB_MERCATOR_WKT),
            &[Feature {
                x: 1_113_194.907_9,
                y: 0.0,
                name: "Equator",
                value: 0.0,
            }],
        );
        let records = ingest(bare_payload(&dir.path().join("mercator.shp"))).unwrap();

        let (lon, lat) = coordinates(&records[0]);
        assert!((lon - 10.0).abs() < 1e-6, "lon was {lon}");
        assert!(lat.abs() < 1e-6, "lat was {lat}");
    }

    #[test]
    fn a_layer_whose_prj_is_wgs84_is_emitted_with_the_coordinates_the_source_stored() {
        let dir = TempDir::new().unwrap();
        write_point_layer(
            dir.path(),
            "points",
            Some(WGS84_WKT),
            &[Feature {
                x: 14.5058,
                y: 46.0569,
                name: "Ljubljana",
                value: 0.0,
            }],
        );
        let records = ingest(bare_payload(&dir.path().join("points.shp"))).unwrap();

        assert_eq!(coordinates(&records[0]), (14.5058, 46.0569));
    }

    #[test]
    fn an_absent_prj_passes_coordinates_through_unchanged_and_records_the_lone_layer_as_unprojected() {
        let dir = TempDir::new().unwrap();
        write_point_layer(
            dir.path(),
            "stations",
            None,
            &[Feature {
                x: 14.5,
                y: 46.05,
                name: "Alpha",
                value: 1.5,
            }],
        );
        let (records, unprojected) = ingest_unprojected(bare_payload(&dir.path().join("stations.shp")));

        let (lon, lat) = coordinates(&records[0]);
        assert!((lon - 14.5).abs() < 1e-9, "lon was {lon}");
        assert!((lat - 46.05).abs() < 1e-9, "lat was {lat}");
        assert_eq!(unprojected, [UnprojectedLayer { collection: None }]);
    }

    #[test]
    fn a_layer_with_a_prj_is_not_recorded_as_unprojected() {
        let dir = TempDir::new().unwrap();
        sample(dir.path(), "stations", Some(WGS84_WKT));

        let (records, unprojected) = ingest_unprojected(bare_payload(&dir.path().join("stations.shp")));

        assert_eq!(records.len(), 3);
        assert_eq!(unprojected, []);
    }

    #[test]
    fn each_layer_of_a_bundle_without_a_prj_is_recorded_by_its_collection_in_reading_order() {
        let dir = TempDir::new().unwrap();
        let layer_dir = TempDir::new().unwrap();
        sample(layer_dir.path(), "roads", None);
        sample(layer_dir.path(), "poi", Some(WGS84_WKT));
        sample(layer_dir.path(), "areas", None);
        let payload = zip_payload(layer_dir.path(), &dir.path().join("bundle.zip"));

        let (records, unprojected) = ingest_unprojected(payload);

        assert_eq!(records.len(), 9);
        assert_eq!(
            unprojected,
            [
                UnprojectedLayer {
                    collection: Some(CollectionName::from("areas"))
                },
                UnprojectedLayer {
                    collection: Some(CollectionName::from("roads"))
                },
            ]
        );
    }

    #[test]
    fn an_empty_layer_without_a_prj_is_not_recorded_as_unprojected() {
        let dir = TempDir::new().unwrap();
        write_point_layer(dir.path(), "stations", None, &[]);

        let (records, unprojected) = ingest_unprojected(bare_payload(&dir.path().join("stations.shp")));

        assert!(records.is_empty());
        assert_eq!(unprojected, []);
    }

    #[test]
    fn a_layer_without_a_prj_whose_every_record_is_deleted_is_not_recorded_as_unprojected() {
        let dir = TempDir::new().unwrap();
        sample(dir.path(), "stations", None);
        for index in 0..3 {
            mark_record_deleted(&dir.path().join("stations.dbf"), index);
        }

        let (records, unprojected) = ingest_unprojected(bare_payload(&dir.path().join("stations.shp")));

        assert!(records.is_empty());
        assert_eq!(unprojected, []);
    }

    #[test]
    fn only_the_layers_of_a_bundle_without_a_prj_that_gave_a_geometry_are_recorded() {
        let dir = TempDir::new().unwrap();
        let layer_dir = TempDir::new().unwrap();
        sample(layer_dir.path(), "areas", None);
        write_point_layer(layer_dir.path(), "roads", None, &[]);
        let payload = zip_payload(layer_dir.path(), &dir.path().join("bundle.zip"));

        let (records, unprojected) = ingest_unprojected(payload);

        assert_eq!(records.len(), 3);
        assert_eq!(
            unprojected,
            [UnprojectedLayer {
                collection: Some(CollectionName::from("areas"))
            }]
        );
    }

    #[test]
    fn a_windows_1250_cpg_decodes_accented_attributes_without_mojibake() {
        let dir = TempDir::new().unwrap();
        let stem = "cesta";
        // Write the .dbf bytes in Windows-1250 so a naive UTF-8 read would mangle them.
        let table = TableWriterBuilder::with_encoding(code_pages::CP1250)
            .add_character_field(FieldName::try_from("name").unwrap(), 50)
            .build_table_info();
        let mut writer = Writer::from_path_with_info(dir.path().join(format!("{stem}.shp")), table).unwrap();
        let mut record = DbaseRecord::default();
        record.insert("name".to_string(), FieldValue::Character(Some("Črešnja".to_string())));
        writer.write_shape_and_record(&ShpPoint::new(14.5, 46.05), &record).unwrap();
        drop(writer);
        // dBase's `.cpg` label table (via `DynEncoding::from_name`) keys Windows-1250 as "CP1250"/"1250",
        // the labels GDAL/QGIS emit; the verbose "windows-1250" spelling is not one it maps.
        fs::write(dir.path().join(format!("{stem}.cpg")), "CP1250").unwrap();

        let records = ingest(bare_payload(&dir.path().join(format!("{stem}.shp")))).unwrap();
        assert_eq!(property(properties(&records[0]), "name").and_then(Value::as_str), Some("Črešnja"));
    }

    #[test]
    fn a_single_layer_zip_matches_the_bare_case() {
        let dir = TempDir::new().unwrap();
        let layer_dir = TempDir::new().unwrap();
        sample(layer_dir.path(), "stations", Some(WGS84_WKT));
        let payload = zip_payload(layer_dir.path(), &dir.path().join("bundle.zip"));
        let records = ingest(payload).unwrap();

        assert_eq!(records.len(), 3);
        assert!(records.iter().all(|record| record.collection().is_none()));
    }

    #[test]
    fn a_multi_layer_zip_tags_records_with_their_layer_collection() {
        let dir = TempDir::new().unwrap();
        let layer_dir = TempDir::new().unwrap();
        write_point_layer(
            layer_dir.path(),
            "roads",
            Some(WGS84_WKT),
            &[
                Feature {
                    x: 14.0,
                    y: 46.0,
                    name: "R1",
                    value: 1.0,
                },
                Feature {
                    x: 14.1,
                    y: 46.1,
                    name: "R2",
                    value: 2.0,
                },
            ],
        );
        write_point_layer(
            layer_dir.path(),
            "poi",
            Some(WGS84_WKT),
            &[
                Feature {
                    x: 15.0,
                    y: 47.0,
                    name: "P1",
                    value: 1.0,
                },
                Feature {
                    x: 15.1,
                    y: 47.1,
                    name: "P2",
                    value: 2.0,
                },
                Feature {
                    x: 15.2,
                    y: 47.2,
                    name: "P3",
                    value: 3.0,
                },
            ],
        );
        let payload = zip_payload(layer_dir.path(), &dir.path().join("bundle.zip"));
        let records = ingest(payload).unwrap();

        let mut per_collection: HashMap<String, usize> = HashMap::new();
        for record in &records {
            let label = record
                .collection()
                .as_ref()
                .map(CollectionName::as_str)
                .expect("a multi-layer bundle tags every record");
            *per_collection.entry(label.to_string()).or_default() += 1;
        }
        assert_eq!(per_collection.get("roads"), Some(&2));
        assert_eq!(per_collection.get("poi"), Some(&3));
    }

    #[test]
    fn a_shp_without_a_companion_dbf_is_a_missing_dbf_error() {
        let dir = TempDir::new().unwrap();
        sample(dir.path(), "stations", Some(WGS84_WKT));
        fs::remove_file(dir.path().join("stations.dbf")).unwrap();

        let error = ingest(bare_payload(&dir.path().join("stations.shp"))).unwrap_err();
        assert!(matches!(error, IngestorError::Shapefile(ShapefileIngestError::MissingDbf { .. })));
    }

    /// Each record's name, `value` attribute, and point, in reading order.
    fn named_points(records: &[Record]) -> Vec<(String, f64, (f64, f64))> {
        records
            .iter()
            .map(|record| {
                let properties = properties(record);
                (
                    property(properties, "name").and_then(Value::as_str).unwrap().to_owned(),
                    property(properties, "value").and_then(Value::as_f64).unwrap(),
                    coordinates(record),
                )
            })
            .collect()
    }

    /// Ingests the sample `stations` layer after marking the `.dbf` records at `deleted` deleted.
    fn stations_without(deleted: &[usize]) -> Vec<Record> {
        let dir = TempDir::new().unwrap();
        sample(dir.path(), "stations", Some(WGS84_WKT));
        for index in deleted {
            mark_record_deleted(&dir.path().join("stations.dbf"), *index);
        }
        ingest(bare_payload(&dir.path().join("stations.shp"))).unwrap()
    }

    #[test]
    fn a_feature_whose_record_is_deleted_is_left_out_and_every_later_feature_keeps_its_own_attributes() {
        assert_eq!(
            named_points(&stations_without(&[1])),
            [("Alpha".to_owned(), 1.5, (14.5, 46.05)), ("Gamma".to_owned(), 3.5, (15.5, 46.15))]
        );
    }

    #[test]
    fn a_deleted_first_record_leaves_out_the_first_feature_alone() {
        assert_eq!(
            named_points(&stations_without(&[0])),
            [("Beta".to_owned(), 2.5, (15.0, 46.10)), ("Gamma".to_owned(), 3.5, (15.5, 46.15))]
        );
    }

    #[test]
    fn a_deleted_last_record_leaves_out_the_last_feature_alone() {
        assert_eq!(
            named_points(&stations_without(&[2])),
            [("Alpha".to_owned(), 1.5, (14.5, 46.05)), ("Beta".to_owned(), 2.5, (15.0, 46.10))]
        );
    }

    #[test]
    fn a_layer_whose_every_record_is_deleted_yields_no_record() {
        assert!(stations_without(&[0, 1, 2]).is_empty());
    }

    #[test]
    fn a_deleted_record_in_a_bundle_leaves_out_its_feature_alone() {
        let dir = TempDir::new().unwrap();
        let layer_dir = TempDir::new().unwrap();
        sample(layer_dir.path(), "stations", Some(WGS84_WKT));
        mark_record_deleted(&layer_dir.path().join("stations.dbf"), 1);
        let records = ingest(zip_payload(layer_dir.path(), &dir.path().join("bundle.zip"))).unwrap();

        assert_eq!(
            named_points(&records),
            [("Alpha".to_owned(), 1.5, (14.5, 46.05)), ("Gamma".to_owned(), 3.5, (15.5, 46.15))]
        );
    }

    #[test]
    fn a_bytes_payload_is_rejected_because_a_shapefile_needs_files() {
        let payload = ProfiledPayload::new(
            CollectedPayload::Bytes(BytesPayload::new(vec![0x00, 0x00, 0x27, 0x0A], Some(DataFormat::Shapefile), EncodingHint::NONE)),
            Profile::new(DataFormat::Shapefile, media_type!(APPLICATION / OCTET_STREAM), 1.0),
        );
        let error = ShapefileIngestor::from_payload(payload, 4).unwrap_err();
        assert!(matches!(error, IngestorError::Shapefile(ShapefileIngestError::RequiresFile)));
    }

    #[test]
    fn a_consumed_ingestor_cannot_be_streamed_again() {
        let ingestor = ShapefileIngestor {
            carrier: None,
            source: Input::Local(PathBuf::from("stations.shp")),
            batch_size: 4,
            unprojected: Arc::default(),
        };
        let (tx, _rx) = sync_channel(4);
        let result = Box::new(ingestor).ingest(ChannelSender::bounded(tx));
        assert!(matches!(result, Err(IngestorError::CannotBeStreamedTwice)));
    }

    #[test]
    fn a_zip_bundle_is_read_by_content_not_extension_and_never_left_on_disk() {
        // The archive is named with a .shp extension yet holds a zip: the carrier must key on the bytes.
        let dir = TempDir::new().unwrap();
        let layer_dir = TempDir::new().unwrap();
        sample(layer_dir.path(), "stations", Some(WGS84_WKT));
        let misnamed = dir.path().join("input.shp");
        let payload = zip_payload(layer_dir.path(), &misnamed);
        // Confirm the fixture really is a zip under a .shp name.
        assert!(ZipArchive::new(Cursor::new(fs::read(&misnamed).unwrap())).is_ok());

        let records = ingest(payload).unwrap();
        assert_eq!(records.len(), 3);
    }

    #[test]
    fn a_whole_number_in_a_numeric_field_reaches_the_record_as_an_integer() {
        let properties = numbers_properties();
        assert_eq!(properties.get("ID"), Some(&json!(1)));
        assert_eq!(properties.get("NEGATIVE"), Some(&json!(-42)));
    }

    #[test]
    fn a_whole_number_past_two_to_the_fifty_third_keeps_every_digit() {
        assert_eq!(numbers_properties().get("OSM_ID"), Some(&json!(9_007_199_254_740_993_i64)));
    }

    #[test]
    fn a_numeric_field_with_decimals_reaches_the_record_as_the_double_its_text_states() {
        assert_eq!(numbers_properties().get("SHARE"), Some(&json!(2.5)));
    }

    #[test]
    fn a_float_field_reaches_the_record_as_the_double_its_text_states_not_a_widened_single() {
        assert_eq!(numbers_properties().get("LATITUDE"), Some(&json!(46.0569)));
    }

    #[test]
    fn a_whole_number_past_the_integer_range_reaches_the_record_as_the_double_nearest_its_text() {
        assert_eq!(numbers_properties().get("HUGE"), Some(&json!(1e20)));
    }

    #[test]
    fn a_null_numeric_field_is_left_out_of_the_record() {
        assert_eq!(numbers_properties().get("EMPTY"), None);
    }

    #[test]
    fn fields_reach_the_record_in_the_order_the_table_declares_them() {
        let properties = numbers_properties();
        let names: Vec<&str> = properties.keys().map(String::as_str).collect();
        assert_eq!(names, ["ID", "NEGATIVE", "OSM_ID", "SHARE", "LATITUDE", "HUGE"]);
    }
}
