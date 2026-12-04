use crate::snapshot::{
    entity_line::EntityLine,
    error::SnapshotError,
    header::{SNAPSHOT_FORMAT, SnapshotHeader},
};
use cassiopeia_json_lines::{line_number::LineNumber, line_reader::LineReader, versioned_file};
use std::io::BufRead;

/// Reads a snapshot line by line, so a snapshot of any size is read in the memory of one entity.
///
/// The reader yields every entity line after the header, in file order, each with its line number,
/// and stops at the first line it cannot read.
pub struct SnapshotReader<R> {
    /// The lines after the header.
    lines: LineReader<R, EntityLine>,
}

impl<R: BufRead> SnapshotReader<R> {
    /// Reads the header of the snapshot `source` holds and returns it with a reader of the lines
    /// that follow it.
    ///
    /// # Errors
    ///
    /// Returns [`SnapshotError::MissingHeader`] for an empty snapshot or one whose first line is no
    /// header, [`SnapshotError::UnsupportedVersion`] and [`SnapshotError::Malformed`] for a header
    /// Cassiopeia cannot read, and [`SnapshotError::Read`] when the text cannot be read.
    pub fn open(source: R) -> Result<(SnapshotHeader, SnapshotReader<R>), SnapshotError> {
        let (header, lines) = versioned_file::open(source, &SNAPSHOT_FORMAT)?;
        Ok((header, SnapshotReader { lines }))
    }
}

impl<R: BufRead> Iterator for SnapshotReader<R> {
    type Item = Result<(LineNumber, EntityLine), SnapshotError>;

    fn next(&mut self) -> Option<Result<(LineNumber, EntityLine), SnapshotError>> {
        self.lines.next().map(|read| read.map_err(SnapshotError::from))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        api_root::ApiRoot,
        snapshot::{
            entity_line::EntityLine,
            error::SnapshotError,
            header::SnapshotHeader,
            read_kind::ReadKind,
            reader::SnapshotReader,
            writer::SnapshotWriter,
        },
        tenancy::tenant::Tenant,
    };
    use cassiopeia_json_lines::line_number::LineNumber;
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::io::Cursor;
    use url::Url;

    const HEADER: &str = r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example/v2","read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#;

    const ENTITY: &str = r#"{"entity":{"id":"a","type":"T"}}"#;

    fn read_all(text: &str) -> Result<(SnapshotHeader, Vec<(LineNumber, EntityLine)>), SnapshotError> {
        let (header, reader) = SnapshotReader::open(Cursor::new(text.as_bytes()))?;
        Ok((header, reader.collect::<Result<Vec<_>, _>>()?))
    }

    /// The line `text` is refused at as malformed, if it is.
    fn malformed_at(text: &str) -> Option<u64> {
        match read_all(text) {
            Err(SnapshotError::Malformed { line, .. }) => Some(line.get()),
            Ok(_) | Err(SnapshotError::MissingHeader | SnapshotError::UnsupportedVersion { .. } | SnapshotError::Read { .. }) => None,
        }
    }

    #[test]
    fn a_snapshot_round_trips_in_order() {
        let header = SnapshotHeader::builder()
            .api_root(ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap())
            .tenant(Tenant::try_from("smartcity".to_owned()).unwrap())
            .read(ReadKind::Current)
            .collected_at(Utc.with_ymd_and_hms(2026, 12, 2, 10, 0, 0).unwrap())
            .build();
        let entities = [
            json!({"id": "c", "type": "T", "n": {"type": "Number", "value": 1, "metadata": {}}}),
            json!({"id": "a", "type": "T"}),
            json!({"id": "b", "type": "U", "s": {"type": "Text", "value": "x", "metadata": {}}}),
        ]
        .map(|entity| EntityLine::new(serde_json::from_value(entity).unwrap()));

        let mut writer = SnapshotWriter::start(Vec::new(), &header).unwrap();
        for entity in &entities {
            writer.entity(entity).unwrap();
        }
        let written = String::from_utf8(writer.finish().unwrap()).unwrap();

        let (read_header, read) = read_all(&written).unwrap();
        assert_eq!(read_header, header);
        assert_eq!(
            read.iter().map(|(line, _)| line.get()).collect::<Vec<_>>(),
            [2, 3, 4],
            "each entity is named by its line"
        );
        assert_eq!(read.into_iter().map(|(_, entity)| entity).collect::<Vec<_>>(), entities);
    }

    #[test]
    fn a_header_only_snapshot_has_no_lines() {
        let (header, lines) = read_all(&format!("{HEADER}\n")).unwrap();

        assert_eq!(header.read(), ReadKind::Current);
        assert_eq!(lines, Vec::new());
    }

    #[test]
    fn a_malformed_snapshot_is_refused() {
        assert!(matches!(read_all(""), Err(SnapshotError::MissingHeader)));
        assert!(matches!(read_all("{\"ngsiV2Snapshot\":2}\n"), Err(SnapshotError::UnsupportedVersion { found }) if found == json!(2)));
        assert_eq!(malformed_at(&format!("{HEADER}\n{ENTITY}\nnot json\n")), Some(3));
        assert_eq!(malformed_at(&format!("{HEADER}\n{{\"thing\":{{}}}}\n")), Some(2));
        assert_eq!(malformed_at(&format!("{HEADER}\n{{\"entity\":5}}\n")), Some(2));
    }

    #[test]
    fn a_file_whose_first_line_is_an_entities_response_has_no_header() {
        assert!(matches!(read_all("[{\"id\":\"a\",\"type\":\"T\"}]\n"), Err(SnapshotError::MissingHeader)));
    }

    #[test]
    fn an_entity_line_that_names_a_member_twice_is_malformed_at_its_line() {
        let twice = r#"{"entity":{"id":"a","type":"T","x":{"type":"Number","value":1},"x":{"type":"Number","value":2}}}"#;

        assert_eq!(malformed_at(&format!("{HEADER}\n{ENTITY}\n{twice}\n")), Some(3));
    }

    #[test]
    fn a_header_that_names_a_member_twice_is_malformed_at_line_one() {
        let twice = HEADER.replace(r#""read":"current""#, r#""read":"current","read":"incremental""#);

        assert_eq!(malformed_at(&format!("{twice}\n{ENTITY}\n")), Some(1));
    }

    #[test]
    fn a_line_that_is_not_utf8_is_a_read_failure_at_its_line() {
        let text = [HEADER.as_bytes(), b"\n", ENTITY.as_bytes(), b"\n{\"entity\":{\"id\":\"\xff\"}}\n"].concat();

        let error = SnapshotReader::open(Cursor::new(text)).unwrap().1.collect::<Result<Vec<_>, _>>().unwrap_err();

        assert!(matches!(error, SnapshotError::Read { line, .. } if line.get() == 3), "{error}");
    }

    #[test]
    fn reading_stops_at_the_first_line_it_cannot_read() {
        let (_, mut reader) = SnapshotReader::open(Cursor::new(format!("{HEADER}\nnot json\n{ENTITY}\n").into_bytes())).unwrap();

        assert!(matches!(reader.next(), Some(Err(SnapshotError::Malformed { .. }))));
        assert!(reader.next().is_none());
    }

    #[test]
    fn a_last_line_without_a_line_break_is_read() {
        let (_, lines) = read_all(&format!("{HEADER}\n{ENTITY}")).unwrap();

        assert_eq!(lines.len(), 1);
    }
}
