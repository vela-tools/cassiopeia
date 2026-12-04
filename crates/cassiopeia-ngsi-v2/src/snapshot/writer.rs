use crate::snapshot::{entity_line::EntityLine, header::SnapshotHeader};
use cassiopeia_json_lines::{line_writer::LineWriter, write_error::WriteError};
use std::io::{self, Write};

/// Writes a snapshot: its header, then one line per entity.
///
/// It writes only what it is given, and a header holds no credential, so a snapshot never holds a
/// request header or a credential.
pub struct SnapshotWriter<W> {
    /// Where the snapshot is written.
    lines: LineWriter<W>,
}

impl<W: Write> SnapshotWriter<W> {
    /// Starts a snapshot in `target` with `header` as its first line.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError::HeaderTooLong`] when the header line is longer than a reader that tells
    /// a snapshot from other JSON by its first line looks into the file, and [`WriteError::Io`] when
    /// writing to `target` failed.
    pub fn start(target: W, header: &SnapshotHeader) -> Result<SnapshotWriter<W>, WriteError> {
        Ok(SnapshotWriter {
            lines: LineWriter::start(target, header)?,
        })
    }

    /// Writes one entity line.
    ///
    /// # Errors
    ///
    /// Returns the [`io::Error`] writing to the target failed with.
    pub fn entity(&mut self, line: &EntityLine) -> io::Result<()> {
        self.lines.write(line)
    }

    /// Ends the snapshot and returns its target.
    ///
    /// # Errors
    ///
    /// Returns the [`io::Error`] flushing the target failed with.
    pub fn finish(self) -> io::Result<W> {
        self.lines.finish()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        api_root::ApiRoot,
        snapshot::{entity_line::EntityLine, header::SnapshotHeader, read_kind::ReadKind, writer::SnapshotWriter},
        tenancy::{service_path::ServicePath, service_paths::ServicePaths},
    };
    use cassiopeia_json_lines::{versioned_format::HEADER_WINDOW, write_error::WriteError};
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value};
    use url::Url;

    /// E1 of the issue's fixture, as a broker serves it.
    const E1: &str = r#"{"id":"Madrid-28079004","type":"AirQualityObserved","servicePath":{"type":"Text","value":"/Madrid/Stations","metadata":{}},"dateCreated":{"type":"DateTime","value":"2026-11-02T08:00:00.000Z","metadata":{}},"dateModified":{"type":"DateTime","value":"2026-12-02T09:59:41.512Z","metadata":{}},"NO2":{"type":"Number","value":22,"metadata":{"unitCode":{"type":"Text","value":"GQ"},"TimeInstant":{"type":"DateTime","value":"2026-12-02T09:50:00.000Z"}}},"location":{"type":"geo:point","value":"40.4238, -3.7122","metadata":{}},"address":{"type":"StructuredValue","value":{"streetAddress":"Plaza de España","addressLocality":"Madrid"},"metadata":{}}}"#;

    fn header() -> SnapshotHeader {
        SnapshotHeader::builder()
            .api_root(ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap())
            .read(ReadKind::Current)
            .collected_at(Utc.with_ymd_and_hms(2026, 12, 2, 10, 0, 0).unwrap())
            .build()
    }

    #[test]
    fn an_entity_line_holds_the_brokers_json_unchanged() {
        let served: Map<String, Value> = serde_json::from_str(E1).unwrap();
        let mut writer = SnapshotWriter::start(Vec::new(), &header()).unwrap();
        writer.entity(&EntityLine::new(served)).unwrap();

        let written = String::from_utf8(writer.finish().unwrap()).unwrap();

        assert_eq!(written.lines().nth(1), Some(format!(r#"{{"entity":{E1}}}"#).as_str()));
    }

    #[test]
    fn a_snapshot_is_its_header_and_one_line_per_entity() {
        let mut writer = SnapshotWriter::start(Vec::new(), &header()).unwrap();
        writer
            .entity(&EntityLine::new(serde_json::from_str(r#"{"id":"a","type":"T"}"#).unwrap()))
            .unwrap();

        let written = String::from_utf8(writer.finish().unwrap()).unwrap();

        assert_eq!(
            written,
            "{\"ngsiV2Snapshot\":1,\"apiRoot\":\"https://h.example/v2\",\"read\":\"current\",\"collectedAt\":\"2026-12-02T10:00:00Z\"}\n{\"entity\":{\"id\":\"a\",\"type\":\"T\"}}\n"
        );
    }

    #[test]
    fn a_line_break_inside_a_value_stays_inside_its_line() {
        let mut writer = SnapshotWriter::start(Vec::new(), &header()).unwrap();
        writer
            .entity(&EntityLine::new(
                serde_json::from_str(r#"{"id":"a","type":"T","note":{"type":"Text","value":"one\ntwo"}}"#).unwrap(),
            ))
            .unwrap();

        let written = String::from_utf8(writer.finish().unwrap()).unwrap();

        assert_eq!(written.lines().count(), 2);
    }

    /// A header naming `count` distinct service paths of ten levels of 50 characters each.
    fn header_naming(count: usize) -> SnapshotHeader {
        let paths = (0..count)
            .map(|path| {
                let first = format!("{}{path}", "a".repeat(49));
                let rest = vec!["a".repeat(50); 9].join("/");
                ServicePath::try_from(format!("/{first}/{rest}")).unwrap()
            })
            .collect::<Vec<_>>();
        SnapshotHeader::builder()
            .api_root(ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap())
            .service_paths(ServicePaths::try_from(paths).unwrap())
            .read(ReadKind::Current)
            .collected_at(Utc.with_ymd_and_hms(2026, 12, 2, 10, 0, 0).unwrap())
            .build()
    }

    #[test]
    fn a_header_naming_nine_service_paths_of_ten_long_levels_is_refused() {
        let result = SnapshotWriter::start(Vec::new(), &header_naming(9));

        assert!(
            matches!(result, Err(WriteError::HeaderTooLong { length, limit }) if length > HEADER_WINDOW && limit == HEADER_WINDOW),
            "a header that no profiler reads is not written"
        );
    }

    #[test]
    fn a_header_naming_seven_service_paths_of_ten_long_levels_is_written() {
        let writer = SnapshotWriter::start(Vec::new(), &header_naming(7)).unwrap();

        let written = writer.finish().unwrap();

        assert!(written.len() <= HEADER_WINDOW, "{}", written.len());
        assert_eq!(written.last(), Some(&b'\n'));
    }
}
