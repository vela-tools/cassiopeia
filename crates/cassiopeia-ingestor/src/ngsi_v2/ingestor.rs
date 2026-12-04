use crate::{
    error::IngestorError,
    ingestor::Ingestor,
    ngsi_v2::{broker_member::broker_member, error::NgsiV2IngestError, ingest_losses::NgsiV2Losses, record_builder::entity_record},
    record_batches::RecordBatches,
};
use cassiopeia_common::{channel::ChannelSender, input::Input, signal::Signal};
use cassiopeia_ir::{
    payload::{CollectedPayload, ProfiledPayload},
    record::Record,
};
use cassiopeia_ngsi_v2::snapshot::{header::SnapshotHeader, reader::SnapshotReader};
use parking_lot::Mutex;
use std::{fs::File, io::BufReader, sync::Arc};

/// Ingestor for an NGSI-v2 snapshot file.
///
/// The header is read when the ingestor is built, so a file without one fails before any record is
/// read. The entity lines are then streamed, one at a time, each into one record, whichever read the
/// header names.
pub struct NgsiV2Ingestor {
    /// The snapshot's header.
    header: SnapshotHeader,
    /// The lines after the header.
    lines: SnapshotReader<BufReader<File>>,
    /// The input the snapshot was collected from, named in what the run reports about it.
    source: Input,
    /// How many records go downstream at once.
    batch_size: usize,
    /// What the records could not hold, or held without a geometry, shared with the report made once
    /// the snapshot is read.
    losses: Arc<Mutex<NgsiV2Losses>>,
}

impl NgsiV2Ingestor {
    /// Opens the snapshot a profiled payload holds and reads its header.
    ///
    /// # Errors
    ///
    /// Returns [`IngestorError`] when the payload is not a file, the file cannot be opened, or its
    /// header cannot be read.
    pub fn from_payload(payload: ProfiledPayload, batch_size: usize) -> Result<NgsiV2Ingestor, IngestorError> {
        let (path, source) = match payload.into_payload() {
            CollectedPayload::File(file) => file.into_path_and_source(),
            CollectedPayload::Bytes(_) => return Err(NgsiV2IngestError::RequiresFile.into()),
        };
        let file = File::open(&path).map_err(|source| IngestorError::Io { source, path })?;
        let (header, lines) = SnapshotReader::open(BufReader::new(file)).map_err(NgsiV2IngestError::from)?;
        Ok(NgsiV2Ingestor {
            header,
            lines,
            source,
            batch_size,
            losses: Arc::new(Mutex::new(NgsiV2Losses::default())),
        })
    }

    /// The input the snapshot was collected from.
    #[must_use]
    pub const fn source(&self) -> &Input {
        &self.source
    }

    /// What the records could not hold, or held without a geometry, complete once the ingestor has
    /// run.
    #[must_use]
    pub fn losses(&self) -> Arc<Mutex<NgsiV2Losses>> {
        Arc::clone(&self.losses)
    }
}

impl Ingestor for NgsiV2Ingestor {
    fn ingest(self: Box<Self>, sender: ChannelSender<Signal<Vec<Record>, IngestorError>>) -> Result<(), IngestorError> {
        let NgsiV2Ingestor {
            header,
            lines,
            batch_size,
            losses,
            ..
        } = *self;
        let mut losses = losses.lock();
        let mut batches = RecordBatches::new(&sender, batch_size);
        let broker = broker_member(&header);
        for line in lines {
            let (number, entity) = line.map_err(NgsiV2IngestError::from)?;
            // Each entity is one record, which owns its copy of the broker.
            if let Some(record) = entity_record(broker.clone(), number, entity.into_entity(), &mut losses) {
                batches.push(record)?;
            }
        }
        batches.finish()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        error::IngestorError,
        ingestor::Ingestor,
        ngsi_v2::{
            entity_fixture::{
                CURRENT,
                INCREMENTAL,
                LEGACY_LOCATIONS,
                MISSHAPEN_ENTITIES,
                MISSHAPEN_MEMBERS,
                OLD_BROKER,
                current_header,
                e1,
                e2,
                e3,
                e4,
                e5,
                snapshot,
            },
            error::NgsiV2IngestError,
            ingest_losses::{MisshapenEntity, NgsiV2Losses, UnreadableLocation},
            ingestor::NgsiV2Ingestor,
        },
    };
    use cassiopeia_common::{channel::ChannelSender, collection::CollectionName, format::DataFormat, signal::Signal};
    use cassiopeia_data_profiler::profile::Profile;
    use cassiopeia_encoding_detection::encoding_hint::EncodingHint;
    use cassiopeia_ir::{
        payload::{BytesPayload, CollectedPayload, FilePayload, ProfiledPayload},
        record::Record,
    };
    use cassiopeia_json_lines::line_number::LineNumber;
    use cassiopeia_ngsi_v2::{attribute_name::AttributeName, entity::entity_id::EntityId, location_type::LocationType, snapshot::error::SnapshotError};
    use mediatype::media_type;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::{fs, mem, sync::mpsc::sync_channel, thread};
    use temp_dir::TempDir;

    /// The ingestor of a snapshot file holding `text`, with the directory the file lives in.
    fn ingestor(text: &str, batch_size: usize) -> Result<(TempDir, NgsiV2Ingestor), IngestorError> {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("madrid-air-current.jsonl");
        fs::write(&path, text).unwrap();
        let payload = ProfiledPayload::new(
            CollectedPayload::File(FilePayload::local(path, Some(DataFormat::NgsiV2), EncodingHint::NONE)),
            Profile::new(DataFormat::NgsiV2, media_type!(APPLICATION / JSON), 1.0),
        );
        Ok((directory, NgsiV2Ingestor::from_payload(payload, batch_size)?))
    }

    /// What reading a snapshot gave: its records, in their batches, and what the records could not
    /// hold, or held without a geometry.
    #[derive(Debug)]
    struct ReadSnapshot {
        batches: Vec<Vec<Record>>,
        losses: NgsiV2Losses,
    }

    /// What a snapshot holding `text` is read into, in batches of `batch_size`; or the failure the
    /// read ended with.
    fn read_batches(text: &str, batch_size: usize) -> Result<ReadSnapshot, IngestorError> {
        let (_directory, ingestor) = ingestor(text, batch_size)?;
        let losses = ingestor.losses();
        let (tx, rx) = sync_channel(64);
        let reading = thread::spawn(move || Box::new(ingestor).ingest(ChannelSender::bounded(tx)));
        let batches = rx
            .iter()
            .map(|signal| match signal {
                Signal::Data(records) => records,
                Signal::Start | Signal::Stop | Signal::Error(_) | Signal::Meta(_) => panic!("expected a data signal"),
            })
            .collect();
        reading.join().unwrap()?;
        let losses = mem::take(&mut *losses.lock());
        Ok(ReadSnapshot { batches, losses })
    }

    /// The records a snapshot holding `text` is read into.
    fn records(text: &str) -> Vec<Record> {
        read_batches(text, 100).unwrap().batches.into_iter().flatten().collect()
    }

    /// The data of the records a snapshot holding `text` is read into.
    fn data(text: &str) -> Vec<Value> {
        records(text).into_iter().map(|record| Value::Object(record.into_data())).collect()
    }

    #[test]
    fn every_entity_line_gives_one_record_in_the_files_order() {
        let ids: Vec<Value> = data(&snapshot(current_header(), &[e1(), e2(), e3(), e4(), e5()]))
            .into_iter()
            .map(|record| record["entity"]["id"].clone())
            .collect();

        assert_eq!(
            ids,
            [
                json!("Madrid-28079004"),
                json!("urn:ngsi-ld:AirQualityObserved:Madrid-28079008"),
                json!("d-17"),
                json!("urn:ngsi-ld:Device:d-18"),
                json!("alert-7")
            ]
        );
    }

    #[test]
    fn a_record_carries_the_headers_broker() {
        let [record] = <[Value; 1]>::try_from(data(&snapshot(current_header(), &[e1()]))).unwrap();

        assert_eq!(
            record["broker"],
            json!({"url": "https://orion.example.org/v2", "host": "orion.example.org", "tenant": "smartcity"})
        );
    }

    #[test]
    fn a_header_without_a_tenant_gives_a_broker_without_one() {
        let header = r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example:1026/v2","read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#;

        let [record] = <[Value; 1]>::try_from(data(&snapshot(header, &[e1()]))).unwrap();

        assert_eq!(record["broker"], json!({"url": "https://h.example:1026/v2", "host": "h.example"}));
    }

    #[test]
    fn a_record_is_labelled_with_its_entity_type() {
        let collections: Vec<Option<CollectionName>> = records(&snapshot(current_header(), &[e1(), e3()]))
            .iter()
            .map(|record| record.collection().clone())
            .collect();

        assert_eq!(
            collections,
            [Some(CollectionName::from("AirQualityObserved")), Some(CollectionName::from("Device"))]
        );
    }

    #[test]
    fn records_are_sent_in_batches() {
        let ReadSnapshot { batches, .. } = read_batches(&snapshot(current_header(), &[e1(), e2(), e3(), e4(), e5()]), 2).unwrap();

        assert_eq!(batches.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 1]);
    }

    #[test]
    fn an_old_brokers_entities_have_no_service_path() {
        let records = data(OLD_BROKER.text());

        assert_eq!(records.len(), 2);
        assert!(records.iter().all(|record| record["entity"].get("servicePath").is_none()), "{records:?}");
    }

    #[test]
    fn a_snapshot_of_either_read_gives_the_same_record() {
        assert_eq!(data(CURRENT.text())[..1], data(INCREMENTAL.text())[..1]);
    }

    #[test]
    fn an_entity_without_id_or_type_gives_no_record() {
        let ReadSnapshot { batches, losses } = read_batches(MISSHAPEN_ENTITIES.text(), 100).unwrap();

        assert_eq!(batches.into_iter().flatten().count(), 1);
        assert_eq!(losses.misshapen_entities().total(), 3);
        assert_eq!(
            losses.misshapen_entities().named(),
            [MisshapenEntity::Unidentified {
                line: LineNumber::FIRST.next()
            }]
        );
    }

    #[test]
    fn a_member_that_is_no_attribute_is_left_out() {
        let ReadSnapshot { batches, losses } = read_batches(MISSHAPEN_MEMBERS.text(), 100).unwrap();

        let [record] = <[Record; 1]>::try_from(batches.into_iter().flatten().collect::<Vec<_>>()).unwrap();
        assert_eq!(
            record.data()["attributes"],
            json!({
                "name": {"type": "Text", "value": "Sensor C"},
                "batteryLevel": {"type": "Number", "value": 0.5}
            })
        );
        assert_eq!(losses.misshapen_entities().total(), 2);
    }

    /// The `geo:json` Point of `legacy-locations.jsonl`, which its `Feature` and `FeatureCollection`
    /// hold too.
    fn served_point() -> Value {
        json!({"type": "Point", "coordinates": [-3.6823, 40.4215]})
    }

    /// The Point of the `geo:point` texts of `legacy-locations.jsonl`.
    fn text_point() -> Value {
        json!({"type": "Point", "coordinates": [-3.7122, 40.4238]})
    }

    /// The geometries of the readable locations of `legacy-locations.jsonl`, `Zone-1` to `Zone-10`, in
    /// the file's order.
    fn legacy_geometries() -> [Value; 10] {
        [
            served_point(),
            text_point(),
            text_point(),
            text_point(),
            json!({"type": "LineString", "coordinates": [[-3.0, 40.0], [-4.0, 41.0], [-5.0, 42.0]]}),
            json!({"type": "Polygon", "coordinates": [[[-3.0, 40.0], [-3.0, 41.0], [-4.0, 41.0], [-3.0, 40.0]]]}),
            json!({"type": "Polygon", "coordinates": [[[-4.0, 40.0], [-4.0, 41.0], [-3.0, 41.0], [-3.0, 40.0], [-4.0, 40.0]]]}),
            served_point(),
            served_point(),
            served_point(),
        ]
    }

    #[test]
    fn legacy_locations_give_their_geometries_and_keep_their_types_and_values() {
        let ReadSnapshot { batches, .. } = read_batches(LEGACY_LOCATIONS.text(), 100).unwrap();
        let records: Vec<Record> = batches.into_iter().flatten().collect();
        let served: Vec<Value> = LEGACY_LOCATIONS
            .text()
            .lines()
            .skip(1)
            .map(|line| serde_json::from_str::<Value>(line).unwrap()["entity"]["location"].clone())
            .collect();
        let geometries = legacy_geometries();

        assert_eq!(records.len(), 24);
        for (index, record) in records.iter().enumerate() {
            let location = &record.data()["attributes"]["location"];
            let id = &record.data()["entity"]["id"];
            assert_eq!(location["type"], served[index]["type"], "{id}");
            assert_eq!(location.get("value"), served[index].get("value").filter(|value| !value.is_null()), "{id}");
            assert_eq!(location.get("geometry"), geometries.get(index), "{id}");
        }
    }

    #[test]
    fn legacy_locations_that_give_no_geometry_are_counted_naming_the_first() {
        let ReadSnapshot { losses, .. } = read_batches(LEGACY_LOCATIONS.text(), 100).unwrap();

        assert_eq!(losses.unreadable_locations().total(), 14);
        assert_eq!(
            losses.unreadable_locations().named(),
            [UnreadableLocation {
                line: (1..12).fold(LineNumber::FIRST, |line, _| line.next()),
                entity: EntityId::from("Zone-11".to_owned()),
                attribute: AttributeName::from("location".to_owned()),
                kind: LocationType::GeoPoint
            }]
        );
        assert_eq!(losses.misshapen_entities().total(), 0);
    }

    #[test]
    fn a_location_type_written_otherwise_gives_no_geometry_and_no_loss() {
        let zone = r#"{"id":"Zone-0","type":"Zone","location":{"type":"Geo:Point","value":"40.0, -3.0","metadata":{}}}"#;

        let ReadSnapshot { batches, losses } = read_batches(&snapshot(current_header(), &[zone]), 100).unwrap();

        let [record] = <[Record; 1]>::try_from(batches.into_iter().flatten().collect::<Vec<_>>()).unwrap();
        assert_eq!(record.data()["attributes"]["location"], json!({"type": "Geo:Point", "value": "40.0, -3.0"}));
        assert_eq!(losses, NgsiV2Losses::default());
    }

    #[test]
    fn a_line_that_is_no_entity_line_fails_naming_it() {
        let text = format!("{}{{\"entity\":5}}\n", snapshot(current_header(), &[e1()]));

        let error = read_batches(&text, 100).unwrap_err();

        assert!(
            matches!(&error, IngestorError::NgsiV2(NgsiV2IngestError::Snapshot(SnapshotError::Malformed { line, .. })) if line.get() == 3),
            "{error:?}"
        );
    }

    #[test]
    fn a_file_without_a_header_fails_when_the_ingestor_is_built() {
        let result = ingestor(r#"[{"id":"a","type":"T"}]"#, 100);

        assert!(matches!(
            result,
            Err(IngestorError::NgsiV2(NgsiV2IngestError::Snapshot(SnapshotError::MissingHeader)))
        ));
    }

    #[test]
    fn a_bytes_payload_is_refused() {
        let payload = ProfiledPayload::new(
            CollectedPayload::Bytes(BytesPayload::new(snapshot(current_header(), &[e1()]).into_bytes(), None, EncodingHint::NONE)),
            Profile::new(DataFormat::NgsiV2, media_type!(APPLICATION / JSON), 1.0),
        );

        assert!(matches!(
            NgsiV2Ingestor::from_payload(payload, 100),
            Err(IngestorError::NgsiV2(NgsiV2IngestError::RequiresFile))
        ));
    }
}
