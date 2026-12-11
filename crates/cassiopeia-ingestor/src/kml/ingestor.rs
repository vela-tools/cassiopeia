use crate::{
    error::IngestorError,
    ingestor::Ingestor,
    kml::{
        element_depth::check_element_depth,
        error::KmlIngestError,
        extended_data::extract_extended_data,
        geometry::kml_geometry_to_geojson,
        kmz::KmzArchive,
        time_primitive::extract_time_primitive,
    },
    record_batches::RecordBatches,
};
use ::kml::{Error as KmlError, Kml, KmlReader, types::Placemark};
use cassiopeia_common::{channel::ChannelSender, collection::CollectionName, format::DataFormat, signal::Signal};
use cassiopeia_ir::{
    payload::{CollectedPayload, ProfiledPayload},
    record::Record,
};
use convert_case::ccase;
use serde_json::{Map, Value};
use std::{
    fs::File,
    io::{BufRead, BufReader, Seek},
    panic::resume_unwind,
    thread::Builder,
};

/// The stack a KML document is parsed on.
///
/// The `kml` crate parses nested elements by recursion. A document nested [`MAX_ELEMENT_DEPTH`]
/// folders deep needs several megabytes of stack in an unoptimised build, more than the 2 MiB a
/// spawned thread has by default, and a fraction of that in an optimised one.
///
/// [`MAX_ELEMENT_DEPTH`]: crate::kml::element_depth::MAX_ELEMENT_DEPTH
const PARSE_STACK_SIZE: usize = 8 * 1024 * 1024;

enum KmlSource {
    Kml(BufReader<File>),
    Kmz(KmzArchive<File>),
}

/// Ingestor for KML and KMZ (Keyhole Markup Language) data.
///
/// Supports KML and KMZ files with nested `Document` and `Folder` structures. Each
/// `Placemark` becomes a record with the same shape as `GeoJSON`: a `properties`
/// object plus a `geometry` field. A document whose elements nest deeper than
/// [`MAX_ELEMENT_DEPTH`] is refused.
///
/// [`MAX_ELEMENT_DEPTH`]: crate::kml::element_depth::MAX_ELEMENT_DEPTH
pub struct KmlIngestor {
    reader: Option<KmlSource>,
    batch_size: usize,
}

impl KmlIngestor {
    /// Creates a KML or KMZ ingestor from a profiled payload.
    ///
    /// # Errors
    ///
    /// Returns [`IngestorError`] when the payload is not a file, the file cannot be opened, or a KMZ
    /// file cannot be opened as a zip archive.
    pub fn from_payload(payload: ProfiledPayload, batch_size: usize) -> Result<KmlIngestor, IngestorError> {
        let format = *payload.profile().format();
        let path = match payload.into_payload() {
            CollectedPayload::File(f) => f.into_path(),
            CollectedPayload::Bytes(_) => return Err(KmlIngestError::RequiresFile.into()),
        };
        let file = File::open(&path).map_err(|e| IngestorError::Io { source: e, path })?;

        let source = match format {
            DataFormat::Kmz => KmlSource::Kmz(KmzArchive::open(file)?),
            DataFormat::Auto
            | DataFormat::Csv
            | DataFormat::Json
            | DataFormat::GeoJson
            | DataFormat::Kml
            | DataFormat::Grib
            | DataFormat::Shapefile
            | DataFormat::GeoPackage
            | DataFormat::NetCdf
            | DataFormat::Xml
            | DataFormat::SensorThings
            | DataFormat::NgsiV2 => KmlSource::Kml(BufReader::new(file)),
        };

        Ok(KmlIngestor {
            reader: Some(source),
            batch_size,
        })
    }

    /// Parses a whole KML document from a reader.
    fn read_document<B: BufRead>(reader: B) -> Result<Kml<f64>, KmlIngestError> {
        KmlReader::from_reader(reader).read().map_err(KmlIngestError::Read)
    }

    /// Parses the document of `source`, refusing it before the parse when its elements nest deeper
    /// than [`MAX_ELEMENT_DEPTH`].
    ///
    /// [`MAX_ELEMENT_DEPTH`]: crate::kml::element_depth::MAX_ELEMENT_DEPTH
    fn parse(source: KmlSource) -> Result<Kml<f64>, KmlIngestError> {
        match source {
            KmlSource::Kml(mut reader) => {
                check_element_depth(&mut reader)?;
                reader.rewind().map_err(KmlError::from)?;
                Self::read_document(reader)
            }
            KmlSource::Kmz(mut archive) => {
                check_element_depth(BufReader::new(archive.root_document()?))?;
                Self::read_document(BufReader::new(archive.root_document()?))
            }
        }
    }

    /// Converts a KML placemark into a GeoJSON-style record.
    ///
    /// When `namespace` is set (derived from the enclosing folder name), the
    /// record is nested under that key so multiple folders can contribute
    /// different data to the same entity after deep-merging.
    ///
    /// The routing `collection` and the data `namespace` are deliberately distinct views of the same
    /// folder: `collection` keeps the folder name verbatim (`"Camera Area"`) for the manifest to
    /// route on, while `namespace` is its `snake_cased` form (`camera_area`) that wraps the nested data
    /// a `Collections` mapping references as `{{ camera_area.properties.… }}`.
    fn placemark_to_record(folder_name: Option<String>, namespace: Option<&str>, placemark: Placemark, collection: Option<CollectionName>) -> Record {
        let mut inner = Map::new();
        let mut properties = Map::new();

        if let Some(folder) = folder_name {
            properties.insert("folder".to_string(), Value::String(folder));
        }
        if let Some(name) = placemark.name {
            properties.insert("name".to_string(), Value::String(name));
        }
        if let Some(description) = placemark.description {
            properties.insert("description".to_string(), Value::String(description));
        }

        extract_time_primitive(&placemark.children, &mut properties);
        extract_extended_data(&placemark.children, &mut properties);

        if let Some(id) = placemark.attrs.get("id") {
            inner.insert("id".to_string(), Value::String(id.clone()));
        }

        if let Some(geometry) = placemark.geometry
            && let Some(geo_json) = kml_geometry_to_geojson(&geometry)
        {
            inner.insert("geometry".to_string(), geo_json);
        }

        inner.insert("properties".to_string(), Value::Object(properties));

        let data = match namespace {
            Some(ns) => {
                let mut root = Map::new();
                root.insert(ns.to_string(), Value::Object(inner));
                root
            }
            None => inner,
        };

        Record::new(collection, data)
    }

    /// Parses the document and collects its placemarks on a thread of their own, whose stack holds
    /// the parse of a document nested [`MAX_ELEMENT_DEPTH`] deep.
    ///
    /// [`MAX_ELEMENT_DEPTH`]: crate::kml::element_depth::MAX_ELEMENT_DEPTH
    fn read_placemarks(source: KmlSource) -> Result<Vec<(Option<String>, Placemark)>, KmlIngestError> {
        let parse = Builder::new()
            .stack_size(PARSE_STACK_SIZE)
            .spawn(move || Self::parse_placemarks(source))
            .map_err(KmlIngestError::ParseThread)?;
        // A panic in the parse is raised again, so the ingestor fails as it did when it parsed on its
        // own thread.
        parse.join().unwrap_or_else(|panic| resume_unwind(panic))
    }

    /// Parses the document and collects its placemarks.
    fn parse_placemarks(source: KmlSource) -> Result<Vec<(Option<String>, Placemark)>, KmlIngestError> {
        let mut placemarks = Vec::new();
        Self::collect_placemarks(Self::parse(source)?, None, &mut placemarks);
        Ok(placemarks)
    }

    /// Recursively collects all placemarks, tracking the enclosing folder name
    /// so it can be injected as a property.
    fn collect_placemarks(kml: Kml, folder_name: Option<&str>, placemarks: &mut Vec<(Option<String>, Placemark)>) {
        match kml {
            Kml::KmlDocument(doc) => {
                for element in doc.elements {
                    Self::collect_placemarks(element, folder_name, placemarks);
                }
            }
            Kml::Document { elements, .. } => {
                for element in elements {
                    Self::collect_placemarks(element, folder_name, placemarks);
                }
            }
            Kml::Folder(folder) => {
                let name = folder.name.as_deref().or(folder_name);
                for element in folder.elements {
                    Self::collect_placemarks(element, name, placemarks);
                }
            }
            Kml::Placemark(placemark) => {
                placemarks.push((folder_name.map(str::to_string), placemark));
            }
            // `kml::Kml` is `#[non_exhaustive]`; only container and placemark
            // kinds carry placemarks, everything else is skipped. The trailing
            // wildcard is required to cover hidden future kinds.
            Kml::Scale(_)
            | Kml::Orientation(_)
            | Kml::Point(_)
            | Kml::Location(_)
            | Kml::LineString(_)
            | Kml::LinearRing(_)
            | Kml::Polygon(_)
            | Kml::MultiGeometry(_)
            | Kml::Style(_)
            | Kml::StyleMap(_)
            | Kml::Pair(_)
            | Kml::BalloonStyle(_)
            | Kml::IconStyle(_)
            | Kml::Icon(_)
            | Kml::LabelStyle(_)
            | Kml::LineStyle(_)
            | Kml::PolyStyle(_)
            | Kml::ListStyle(_)
            | Kml::LinkTypeIcon(_)
            | Kml::Link(_)
            | Kml::ResourceMap(_)
            | Kml::Alias(_)
            | Kml::Data(_)
            | Kml::SchemaData(_)
            | Kml::SimpleArrayData(_)
            | Kml::SimpleData(_)
            | Kml::Element(_)
            | _ => {}
        }
    }
}

impl Ingestor for KmlIngestor {
    fn ingest(mut self: Box<Self>, sender: ChannelSender<Signal<Vec<Record>, IngestorError>>) -> Result<(), IngestorError> {
        let source = self.reader.take().ok_or(IngestorError::CannotBeStreamedTwice)?;
        let placemarks = Self::read_placemarks(source)?;

        let mut batches = RecordBatches::new(&sender, self.batch_size);

        for (folder_name, placemark) in placemarks {
            let namespace = folder_name.as_deref().map(|n| ccase!(snake, n));
            // The verbatim folder name is the routing key; a folder-less placemark stays `None` and
            // ingests fine, becoming an error only under a `Collections` mapping binding.
            let collection = folder_name.as_deref().map(CollectionName::from);
            let record = Self::placemark_to_record(folder_name, namespace.as_deref(), placemark, collection);
            batches.push(record)?;
        }
        batches.finish()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        error::IngestorError,
        ingestor::Ingestor,
        kml::{element_depth::MAX_ELEMENT_DEPTH, error::KmlIngestError, ingestor::KmlIngestor},
    };
    use cassiopeia_common::{channel::ChannelSender, collection::CollectionName, format::DataFormat, signal::Signal};
    use cassiopeia_data_profiler::profile::Profile;
    use cassiopeia_encoding_detection::encoding_hint::EncodingHint;
    use cassiopeia_ir::{
        payload::{CollectedPayload, FilePayload, ProfiledPayload},
        record::Record,
    };
    use mediatype::media_type;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::{collections::HashMap, fs::File, io::Write, sync::mpsc::sync_channel, thread};
    use temp_dir::TempDir;
    use zip::{ZipWriter, write::SimpleFileOptions};

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2">
  <Document>
    <Placemark>
      <name>Station A</name>
      <Point><coordinates>14.5,46.05,0</coordinates></Point>
    </Placemark>
  </Document>
</kml>"#;

    fn profiled_kml(contents: &str) -> (TempDir, ProfiledPayload) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("data.kml");
        File::create(&path).unwrap().write_all(contents.as_bytes()).unwrap();
        let payload = ProfiledPayload::new(
            CollectedPayload::File(FilePayload::local(path, Some(DataFormat::Kml), EncodingHint::NONE)),
            Profile::new(DataFormat::Kml, media_type!(APPLICATION / vnd::GOOGLE_EARTH_KML + XML), 1.0),
        );
        (dir, payload)
    }

    fn profiled_kmz(contents: &str) -> (TempDir, ProfiledPayload) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("data.kmz");
        let file = File::create(&path).unwrap();
        let mut archive = ZipWriter::new(file);
        archive.start_file("doc.kml", SimpleFileOptions::default()).unwrap();
        archive.write_all(contents.as_bytes()).unwrap();
        archive.finish().unwrap();
        let payload = ProfiledPayload::new(
            CollectedPayload::File(FilePayload::local(path, Some(DataFormat::Kmz), EncodingHint::NONE)),
            Profile::new(DataFormat::Kmz, media_type!(APPLICATION / vnd::GOOGLE_EARTH_KMZ), 1.0),
        );
        (dir, payload)
    }

    fn ingest_all(payload: ProfiledPayload) -> Vec<Record> {
        let ingestor = KmlIngestor::from_payload(payload, 8).unwrap();
        let (tx, rx) = sync_channel(4);
        thread::spawn(move || Box::new(ingestor).ingest(ChannelSender::bounded(tx)));
        rx.iter()
            .flat_map(|signal| {
                let Signal::Data(records) = signal else {
                    panic!("expected a data signal");
                };
                records
            })
            .collect()
    }

    #[test]
    fn a_placemark_becomes_a_record_with_properties_and_geometry() {
        let records = ingest_all(profiled_kml(SAMPLE).1);
        assert_eq!(records.len(), 1);

        let data = records[0].data();
        let properties = data.get("properties").and_then(Value::as_object).unwrap();
        assert_eq!(properties.get("name"), Some(&Value::String("Station A".to_string())));
        assert!(data.contains_key("geometry"));
    }

    // Three sibling folders under one Document, each an implicit schema with its own geometry kind
    // and ExtendedData. Folder names carry a space (routing must keep them verbatim), and counts
    // are 2/2/3.
    const THREE_FOLDERS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2">
  <Document>
    <Folder>
      <name>Camera</name>
      <Placemark>
        <name>Cam A</name>
        <ExtendedData><Data name="deviceId"><value>cam-a</value></Data></ExtendedData>
        <Point><coordinates>4.30,52.07,0</coordinates></Point>
      </Placemark>
      <Placemark>
        <name>Cam B</name>
        <ExtendedData><Data name="deviceId"><value>cam-b</value></Data></ExtendedData>
        <Point><coordinates>4.31,52.08,0</coordinates></Point>
      </Placemark>
    </Folder>
    <Folder>
      <name>Camera Area</name>
      <Placemark>
        <name>Area A</name>
        <ExtendedData><Data name="areaId"><value>area-a</value></Data></ExtendedData>
        <LineString><coordinates>4.30,52.07,0 4.31,52.08,0</coordinates></LineString>
      </Placemark>
      <Placemark>
        <name>Area B</name>
        <ExtendedData><Data name="areaId"><value>area-b</value></Data></ExtendedData>
        <LineString><coordinates>4.32,52.09,0 4.33,52.10,0</coordinates></LineString>
      </Placemark>
    </Folder>
    <Folder>
      <name>Flowcount</name>
      <Placemark>
        <name>Flow A</name>
        <ExtendedData><Data name="flowId"><value>flow-a</value></Data></ExtendedData>
        <Polygon><outerBoundaryIs><LinearRing><coordinates>4.30,52.07,0 4.31,52.07,0 4.31,52.08,0 4.30,52.07,0</coordinates></LinearRing></outerBoundaryIs></Polygon>
      </Placemark>
      <Placemark>
        <name>Flow B</name>
        <ExtendedData><Data name="flowId"><value>flow-b</value></Data></ExtendedData>
        <Point><coordinates>4.34,52.11,0</coordinates></Point>
      </Placemark>
      <Placemark>
        <name>Flow C</name>
        <ExtendedData><Data name="flowId"><value>flow-c</value></Data></ExtendedData>
        <Point><coordinates>4.35,52.12,0</coordinates></Point>
      </Placemark>
    </Folder>
  </Document>
</kml>"#;

    const FOLDERLESS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2">
  <Document>
    <Placemark>
      <name>Loose</name>
      <Point><coordinates>4.30,52.07,0</coordinates></Point>
    </Placemark>
  </Document>
</kml>"#;

    #[test]
    fn each_placemark_is_tagged_with_its_verbatim_folder_name() {
        let records = ingest_all(profiled_kml(THREE_FOLDERS).1);
        assert_eq!(records.len(), 7);

        let mut per_collection: HashMap<String, usize> = HashMap::new();
        for record in &records {
            let label = record.collection().as_ref().expect("a foldered placemark carries a collection");
            *per_collection.entry(label.as_str().to_string()).or_default() += 1;
        }

        assert_eq!(per_collection.get("Camera"), Some(&2));
        assert_eq!(per_collection.get("Camera Area"), Some(&2));
        assert_eq!(per_collection.get("Flowcount"), Some(&3));
    }

    #[test]
    fn a_foldered_record_nests_its_data_under_the_snake_cased_namespace() {
        let records = ingest_all(profiled_kml(THREE_FOLDERS).1);

        let area = records
            .iter()
            .find(|record| record.collection().as_ref().map(CollectionName::as_str) == Some("Camera Area"))
            .unwrap();
        let nested = area.data().get("camera_area").and_then(Value::as_object).unwrap();
        let properties = nested.get("properties").and_then(Value::as_object).unwrap();
        assert_eq!(properties.get("folder"), Some(&Value::String("Camera Area".to_string())));
        assert_eq!(properties.get("areaId"), Some(&Value::String("area-a".to_string())));
        assert!(nested.contains_key("geometry"));
    }

    #[test]
    fn a_placemark_outside_any_folder_carries_no_collection() {
        let records = ingest_all(profiled_kml(FOLDERLESS).1);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].collection(), &None);
    }

    fn properties_of(record: &Record) -> &serde_json::Map<String, Value> {
        record.data().get("properties").and_then(Value::as_object).unwrap()
    }

    fn single_placemark(body: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2">
  <Document>
    <Placemark>
      <name>Station A</name>
      {body}
      <Point><coordinates>14.5,46.05,0</coordinates></Point>
    </Placemark>
  </Document>
</kml>"#
        )
    }

    #[test]
    fn a_time_stamp_becomes_the_time_stamp_property() {
        let records = ingest_all(profiled_kml(&single_placemark("<TimeStamp><when>2007-01-14T21:05:02Z</when></TimeStamp>")).1);

        assert_eq!(properties_of(&records[0]).get("timeStamp"), Some(&json!("2007-01-14T21:05:02Z")));
    }

    #[test]
    fn a_time_stamp_with_an_offset_passes_through_verbatim() {
        let records = ingest_all(profiled_kml(&single_placemark("<TimeStamp><when>1997-07-16T10:30:15+03:00</when></TimeStamp>")).1);

        assert_eq!(properties_of(&records[0]).get("timeStamp"), Some(&json!("1997-07-16T10:30:15+03:00")));
    }

    #[test]
    fn surrounding_whitespace_in_a_time_value_is_trimmed() {
        let records = ingest_all(profiled_kml(&single_placemark("<TimeStamp>\n  <when>\n    2007-01-14\n  </when>\n</TimeStamp>")).1);

        assert_eq!(properties_of(&records[0]).get("timeStamp"), Some(&json!("2007-01-14")));
    }

    #[test]
    fn a_time_span_becomes_an_object_holding_both_bounds() {
        let records = ingest_all(
            profiled_kml(&single_placemark(
                "<TimeSpan><begin>2026-08-03T10:00:00Z</begin><end>2026-08-03T10:15:00Z</end></TimeSpan>",
            ))
            .1,
        );

        assert_eq!(
            properties_of(&records[0]).get("timeSpan"),
            Some(&json!({"begin": "2026-08-03T10:00:00Z", "end": "2026-08-03T10:15:00Z"}))
        );
    }

    #[test]
    fn an_open_ended_time_span_holds_only_its_present_bound() {
        let records = ingest_all(profiled_kml(&single_placemark("<TimeSpan><begin>1876-08-01</begin></TimeSpan>")).1);

        assert_eq!(properties_of(&records[0]).get("timeSpan"), Some(&json!({"begin": "1876-08-01"})));
    }

    #[test]
    fn empty_time_primitives_contribute_nothing() {
        let records = ingest_all(profiled_kml(&single_placemark("<TimeStamp><when></when></TimeStamp><TimeSpan><begin> </begin></TimeSpan>")).1);
        let properties = properties_of(&records[0]);

        assert!(!properties.contains_key("timeStamp"));
        assert!(!properties.contains_key("timeSpan"));
    }

    #[test]
    fn extended_data_of_the_same_name_takes_precedence_over_the_time_stamp() {
        let records = ingest_all(
            profiled_kml(&single_placemark(
                r#"<TimeStamp><when>2007-01-14T21:05:02Z</when></TimeStamp><ExtendedData><Data name="timeStamp"><value>from-data</value></Data></ExtendedData>"#,
            ))
            .1,
        );

        assert_eq!(properties_of(&records[0]).get("timeStamp"), Some(&json!("from-data")));
    }

    #[test]
    fn a_placemark_without_a_time_primitive_has_no_time_properties() {
        let records = ingest_all(profiled_kml(SAMPLE).1);
        let properties = properties_of(&records[0]);

        assert!(!properties.contains_key("timeStamp"));
        assert!(!properties.contains_key("timeSpan"));
    }

    #[test]
    fn a_foldered_placemark_carries_its_time_stamp_under_the_namespace() {
        let document = r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2">
  <Document>
    <Folder>
      <name>Readings</name>
      <Placemark>
        <TimeStamp><when>2026-08-03T10:00:00Z</when></TimeStamp>
        <Point><coordinates>14.5,46.05,0</coordinates></Point>
      </Placemark>
    </Folder>
  </Document>
</kml>"#;
        let records = ingest_all(profiled_kml(document).1);
        let nested = records[0].data().get("readings").and_then(Value::as_object).unwrap();
        let properties = nested.get("properties").and_then(Value::as_object).unwrap();

        assert_eq!(properties.get("timeStamp"), Some(&json!("2026-08-03T10:00:00Z")));
    }

    #[test]
    fn a_kmz_placemark_becomes_a_record_with_properties_and_geometry() {
        let records = ingest_all(profiled_kmz(SAMPLE).1);
        assert_eq!(records.len(), 1);

        let data = records[0].data();
        let properties = data.get("properties").and_then(Value::as_object).unwrap();
        assert_eq!(properties.get("name"), Some(&Value::String("Station A".to_string())));
        assert!(data.contains_key("geometry"));
    }

    #[test]
    fn a_kmz_whose_root_document_inflates_past_its_limit_is_refused() {
        let padded = SAMPLE.replace("<Document>", &format!("<Document>{}", " ".repeat(4 << 20)));
        let (_dir, payload) = profiled_kmz(&padded);
        let ingestor = KmlIngestor::from_payload(payload, 8).unwrap();
        let (tx, _rx) = sync_channel(4);

        let result = Box::new(ingestor).ingest(ChannelSender::bounded(tx));

        assert!(matches!(result, Err(IngestorError::Kml(KmlIngestError::InflatesPastLimit { .. }))));
    }

    /// A KML document holding one placemark inside `folders` nested folders.
    fn nested_folders(folders: usize) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><kml xmlns="http://www.opengis.net/kml/2.2"><Document>{}<Placemark><name>A</name><Point><coordinates>14.5,46.05,0</coordinates></Point></Placemark>{}</Document></kml>"#,
            "<Folder>".repeat(folders),
            "</Folder>".repeat(folders)
        )
    }

    fn try_ingest(payload: ProfiledPayload) -> Result<(), IngestorError> {
        let ingestor = KmlIngestor::from_payload(payload, 8).unwrap();
        let (tx, _rx) = sync_channel(4);
        Box::new(ingestor).ingest(ChannelSender::bounded(tx))
    }

    #[test]
    fn a_kml_whose_elements_nest_to_the_depth_limit_is_ingested() {
        // `kml`, `Document`, the folders, then `Placemark`, `Point` and `coordinates`.
        let records = ingest_all(profiled_kml(&nested_folders(MAX_ELEMENT_DEPTH - 5)).1);

        assert_eq!(records.len(), 1);
        assert_eq!(properties_of(&records[0]).get("name"), Some(&json!("A")));
    }

    #[test]
    fn a_kml_whose_elements_nest_past_the_depth_limit_is_refused() {
        let result = try_ingest(profiled_kml(&nested_folders(MAX_ELEMENT_DEPTH - 4)).1);

        assert!(matches!(
            result,
            Err(IngestorError::Kml(KmlIngestError::NestedTooDeep { limit: MAX_ELEMENT_DEPTH }))
        ));
    }

    #[test]
    fn a_kml_nested_a_hundred_thousand_folders_deep_is_refused_without_overflowing_the_stack() {
        let result = try_ingest(profiled_kml(&nested_folders(100_000)).1);

        assert!(matches!(result, Err(IngestorError::Kml(KmlIngestError::NestedTooDeep { .. }))));
    }

    #[test]
    fn a_kmz_whose_root_document_nests_past_the_depth_limit_is_refused() {
        // Shallow enough to stay under the archive's inflation limit, so the depth check is what refuses it.
        let result = try_ingest(profiled_kmz(&nested_folders(MAX_ELEMENT_DEPTH - 4)).1);

        assert!(matches!(
            result,
            Err(IngestorError::Kml(KmlIngestError::NestedTooDeep { limit: MAX_ELEMENT_DEPTH }))
        ));
    }

    #[test]
    fn a_kml_document_that_is_not_utf_8_is_still_ingested() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("data.kml");
        let latin1 = SAMPLE
            .replace("Station A", "Caf\u{e9}")
            .chars()
            .map(|c| u8::try_from(u32::from(c)).unwrap())
            .collect::<Vec<u8>>();
        File::create(&path).unwrap().write_all(&latin1).unwrap();
        let payload = ProfiledPayload::new(
            CollectedPayload::File(FilePayload::local(path, Some(DataFormat::Kml), EncodingHint::NONE)),
            Profile::new(DataFormat::Kml, media_type!(APPLICATION / vnd::GOOGLE_EARTH_KML + XML), 1.0),
        );

        assert_eq!(ingest_all(payload).len(), 1);
    }
}
