use crate::{
    content::Content,
    detectors::{Detector, json_lines::NDJSON},
    inspectors::header_line::names_header,
    profile::Profile,
};
use cassiopeia_common::format::DataFormat;
use cassiopeia_ngsi_v2::snapshot::header::SnapshotHeader as NgsiV2Header;
use cassiopeia_sensorthings::snapshot::header::SnapshotHeader as SensorThingsHeader;

/// Detects a snapshot file of one format by the format member of its first line.
///
/// A snapshot is JSON Lines, and its header is a JSON object, so these detectors run before the JSON
/// detector. A first line, within the first 4 KiB, that is a JSON object with the member that names
/// the snapshot format (`sensorthingsSnapshot` or `ngsiV2Snapshot`) is a snapshot, whatever its
/// version and its other members, so a file Cassiopeia cannot read is still told from other JSON,
/// and the ingestor then names the version or the member at fault. Only the first line is read, so a
/// large JSON document is told apart from a snapshot without being parsed here. A SensorThings
/// collection response such as `{"value":[...]}` and an NGSI-v2 entities response such as
/// `[{"id":"a","type":"T"}]` have no such member, so they are still detected as JSON.
pub struct SnapshotDetector {
    /// The format of the files the detector recognises.
    format: DataFormat,
    /// Whether the text of a first line names the format's snapshot.
    names_format: fn(&str) -> bool,
}

impl SnapshotDetector {
    /// The detector of SensorThings snapshots.
    pub const SENSORTHINGS: SnapshotDetector = SnapshotDetector {
        format: DataFormat::SensorThings,
        names_format: SensorThingsHeader::names_format,
    };

    /// The detector of NGSI-v2 snapshots.
    pub const NGSI_V2: SnapshotDetector = SnapshotDetector {
        format: DataFormat::NgsiV2,
        names_format: NgsiV2Header::names_format,
    };
}

impl Detector for SnapshotDetector {
    fn detect(&self, content: &Content<'_>) -> Option<Profile> {
        names_header(content.bytes(), self.names_format).then(|| Profile::new(self.format, NDJSON, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        content::Content,
        detectors::{Detector, snapshot::SnapshotDetector},
        profile_bytes,
    };
    use cassiopeia_common::format::DataFormat;
    use cassiopeia_encoding_detection::encoding_hint::EncodingHint;
    use cassiopeia_json_lines::versioned_format::HEADER_WINDOW;
    use pretty_assertions::{assert_eq, assert_ne};

    const SENSORTHINGS_SNAPSHOT: &str = concat!(
        r#"{"sensorthingsSnapshot":1,"serviceRoot":"https://api-samenmeten.rivm.nl/v1.0","version":"v1.0","read":"latest","collectedAt":"2026-11-12T10:00:00Z"}"#,
        "\n",
        r#"{"datastream":{"@iot.id":56776,"name":"ILM_I68-13-pm10"}}"#,
        "\n"
    );

    /// The header and first entity of the `madrid-air-current.jsonl` fixture.
    const NGSI_V2_SNAPSHOT: &str = concat!(
        r#"{"ngsiV2Snapshot":1,"apiRoot":"https://orion.example.org/v2","tenant":"smartcity","read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#,
        "\n",
        r#"{"entity":{"id":"Madrid-28079004","type":"AirQualityObserved","NO2":{"type":"Number","value":22,"metadata":{}}}}"#,
        "\n"
    );

    #[test]
    fn a_sensorthings_snapshot_file_is_detected() {
        let profile = profile_bytes(SENSORTHINGS_SNAPSHOT.as_bytes(), &EncodingHint::NONE).unwrap();

        assert_eq!(*profile.format(), DataFormat::SensorThings);
        assert_eq!(profile.mime_type().to_string(), "application/x-ndjson");
        assert!((*profile.confidence() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn an_ngsi_v2_snapshot_is_detected() {
        let profile = profile_bytes(NGSI_V2_SNAPSHOT.as_bytes(), &EncodingHint::NONE).unwrap();

        assert_eq!(*profile.format(), DataFormat::NgsiV2);
        assert_eq!(profile.mime_type().to_string(), "application/x-ndjson");
        assert!((*profile.confidence() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_sensorthings_snapshot_of_another_version_is_still_detected() {
        let snapshot = concat!(
            r#"{"sensorthingsSnapshot":2,"serviceRoot":"https://h.example/v1.1","version":"v1.1","read":"latest","collectedAt":"2026-11-12T10:00:00Z"}"#,
            "\n",
            r#"{"datastream":{"@iot.id":5}}"#,
            "\n"
        );

        let profile = profile_bytes(snapshot.as_bytes(), &EncodingHint::NONE).unwrap();

        assert_eq!(*profile.format(), DataFormat::SensorThings);
    }

    #[test]
    fn an_ngsi_v2_snapshot_of_another_version_is_still_detected() {
        let snapshot = concat!(
            r#"{"ngsiV2Snapshot":2,"apiRoot":"https://h.example/v2","read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#,
            "\n",
            r#"{"entity":{"id":"a","type":"T"}}"#,
            "\n"
        );

        let profile = profile_bytes(snapshot.as_bytes(), &EncodingHint::NONE).unwrap();

        assert_eq!(*profile.format(), DataFormat::NgsiV2);
    }

    #[test]
    fn a_sensorthings_snapshot_whose_version_differs_from_its_service_root_is_still_detected() {
        let snapshot = concat!(
            r#"{"sensorthingsSnapshot":1,"serviceRoot":"https://h.example/v1.1","version":"v1.0","read":"latest","collectedAt":"2026-11-12T10:00:00Z"}"#,
            "\n",
            r#"{"datastream":{"@iot.id":5}}"#,
            "\n"
        );

        let profile = profile_bytes(snapshot.as_bytes(), &EncodingHint::NONE).unwrap();

        assert_eq!(*profile.format(), DataFormat::SensorThings);
    }

    #[test]
    fn an_ngsi_v2_snapshot_whose_api_root_does_not_read_is_still_detected() {
        let snapshot = concat!(
            r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example/v1","read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#,
            "\n",
            r#"{"entity":{"id":"a","type":"T"}}"#,
            "\n"
        );

        let profile = profile_bytes(snapshot.as_bytes(), &EncodingHint::NONE).unwrap();

        assert_eq!(*profile.format(), DataFormat::NgsiV2);
    }

    #[test]
    fn a_sensorthings_collection_response_stays_json() {
        let profile = profile_bytes(br#"{"value":[{"@iot.id":1}]}"#, &EncodingHint::NONE).unwrap();

        assert_eq!(*profile.format(), DataFormat::Json);
    }

    #[test]
    fn an_ngsi_v2_entities_response_stays_json() {
        let profile = profile_bytes(br#"[{"id":"a","type":"T"}]"#, &EncodingHint::NONE).unwrap();

        assert_eq!(*profile.format(), DataFormat::Json);
    }

    #[test]
    fn a_snapshot_is_told_from_the_other_formats_snapshot() {
        let sensorthings = profile_bytes(SENSORTHINGS_SNAPSHOT.as_bytes(), &EncodingHint::NONE).unwrap();
        let ngsi_v2 = profile_bytes(NGSI_V2_SNAPSHOT.as_bytes(), &EncodingHint::NONE).unwrap();

        assert_ne!(sensorthings.format(), ngsi_v2.format());
        assert!(SnapshotDetector::NGSI_V2.detect(&Content::new(SENSORTHINGS_SNAPSHOT.as_bytes())).is_none());
        assert!(SnapshotDetector::SENSORTHINGS.detect(&Content::new(NGSI_V2_SNAPSHOT.as_bytes())).is_none());
    }

    #[test]
    fn a_header_past_the_first_four_kibibytes_is_not_detected() {
        let header = r#""ngsiV2Snapshot":1,"apiRoot":"https://h.example/v2","read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#;
        let padding = "x".repeat(5000 - header.len() - r#"{"padding":"","#.len());
        let line = format!(r#"{{"padding":"{padding}",{header}"#);
        assert_eq!(line.len(), 5000);
        assert!(line.find("ngsiV2Snapshot").unwrap() > HEADER_WINDOW);

        assert!(SnapshotDetector::NGSI_V2.detect(&Content::new(format!("{line}\n").as_bytes())).is_none());
        let profile = profile_bytes(format!("{line}\n").as_bytes(), &EncodingHint::NONE).unwrap();
        assert_ne!(*profile.format(), DataFormat::NgsiV2);
    }

    #[test]
    fn a_json_lines_file_without_a_header_is_no_snapshot() {
        let lines = b"{\"entity\":{}}\n{\"entity\":{}}\n";

        assert!(SnapshotDetector::NGSI_V2.detect(&Content::new(lines)).is_none());
        assert!(SnapshotDetector::SENSORTHINGS.detect(&Content::new(lines)).is_none());
    }

    #[test]
    fn a_json_lines_file_whose_first_line_names_the_format_only_nested_is_no_snapshot() {
        assert!(
            SnapshotDetector::NGSI_V2
                .detect(&Content::new(b"{\"meta\":{\"ngsiV2Snapshot\":1}}\n{\"entity\":{}}\n"))
                .is_none()
        );
        assert!(
            SnapshotDetector::SENSORTHINGS
                .detect(&Content::new(b"{\"meta\":{\"sensorthingsSnapshot\":1}}\n{\"a\":2}\n"))
                .is_none()
        );
    }
}
