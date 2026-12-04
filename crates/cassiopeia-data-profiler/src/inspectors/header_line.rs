//! Reads the first line of a line-oriented snapshot within the window every snapshot format's header
//! must end in, and applies a format's reading or recognition of its header to it.

use cassiopeia_json_lines::versioned_format::HEADER_WINDOW;
use std::str;

/// The first line of `bytes`, when it ends within [`HEADER_WINDOW`] and is UTF-8.
///
/// A file without a line break is one line, so a header-only snapshot written without its final
/// `\n` is still read.
pub(crate) fn header_line(bytes: &[u8]) -> Option<&str> {
    let window = bytes.get(..HEADER_WINDOW).unwrap_or(bytes);
    let line = match window.iter().position(|&byte| byte == b'\n') {
        Some(end) => window.get(..end)?,
        None if bytes.len() <= HEADER_WINDOW => window,
        None => return None,
    };
    str::from_utf8(line).ok()
}

/// Reads the header a snapshot format starts with from the first line of `bytes`, or gives `missing`
/// when `bytes` has no first line within [`HEADER_WINDOW`].
///
/// # Errors
///
/// Returns `missing` for a file without a first line within the window, and the error `read` fails
/// with otherwise.
pub(crate) fn read_header<H, E>(bytes: &[u8], read: impl FnOnce(&str) -> Result<H, E>, missing: E) -> Result<H, E> {
    header_line(bytes).map_or(Err(missing), read)
}

/// Whether the first line of `bytes`, which must end within [`HEADER_WINDOW`], is one `names`
/// accepts. A file without such a first line names no format.
pub(crate) fn names_header(bytes: &[u8], names: impl FnOnce(&str) -> bool) -> bool {
    header_line(bytes).is_some_and(names)
}

#[cfg(test)]
mod tests {
    use crate::inspectors::header_line::{header_line, names_header, read_header};
    use cassiopeia_json_lines::versioned_format::HEADER_WINDOW;
    use cassiopeia_ngsi_v2::snapshot::{
        error::SnapshotError as NgsiV2SnapshotError,
        header::SnapshotHeader as NgsiV2Header,
        read_kind::ReadKind as NgsiV2ReadKind,
    };
    use cassiopeia_sensorthings::{
        read_kind::ReadKind as SensorThingsReadKind,
        snapshot::{error::SnapshotError as SensorThingsSnapshotError, header::SnapshotHeader as SensorThingsHeader},
    };
    use pretty_assertions::assert_eq;

    const SENSORTHINGS_HEADER: &str =
        r#"{"sensorthingsSnapshot":1,"serviceRoot":"https://h.example/v1.1","version":"v1.1","read":"incremental","collectedAt":"2026-11-12T10:00:00Z"}"#;

    const NGSI_V2_HEADER: &str = r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example/v2","read":"incremental","collectedAt":"2026-12-02T10:00:00Z"}"#;

    #[test]
    fn a_first_line_within_the_window_is_returned_without_its_line_break() {
        assert_eq!(header_line(b"{\"a\":1}\n{\"b\":2}\n"), Some("{\"a\":1}"));
    }

    #[test]
    fn a_first_line_longer_than_the_window_is_not_returned() {
        let long = format!("{}\n", "a".repeat(HEADER_WINDOW));

        assert_eq!(header_line(long.as_bytes()), None);
    }

    #[test]
    fn a_first_line_that_ends_at_the_end_of_the_window_is_returned() {
        let line = "a".repeat(HEADER_WINDOW - 1);
        let text = format!("{line}\n{line}\n");

        assert_eq!(header_line(text.as_bytes()), Some(line.as_str()));
    }

    #[test]
    fn a_file_without_a_line_break_shorter_than_the_window_is_one_line() {
        assert_eq!(header_line(b"{\"a\":1}"), Some("{\"a\":1}"));
    }

    #[test]
    fn a_file_without_a_line_break_longer_than_the_window_has_no_first_line() {
        let long = "a".repeat(HEADER_WINDOW + 1);

        assert_eq!(header_line(long.as_bytes()), None);
    }

    #[test]
    fn a_first_line_that_is_not_utf8_is_not_returned() {
        assert_eq!(header_line(b"\xff\xfe\n"), None);
    }

    #[test]
    fn the_header_is_read_from_the_first_line_or_the_missing_error_is_given() {
        let read = |line: &str| Ok::<usize, &str>(line.len());

        assert_eq!(read_header(b"abc\nde\n", read, "missing"), Ok(3));
        assert_eq!(read_header(b"\xff\n", read, "missing"), Err("missing"));
    }

    #[test]
    fn a_format_is_named_only_by_a_first_line_within_the_window() {
        let long = format!("{}\n", "a".repeat(HEADER_WINDOW));

        assert!(names_header(b"abc\nde\n", |line| line == "abc"));
        assert!(!names_header(b"abc\nde\n", |line| line == "de"));
        assert!(!names_header(long.as_bytes(), |_| true));
    }

    #[test]
    fn a_sensorthings_snapshot_header_is_read_from_the_first_line_with_or_without_a_final_line_break() {
        let snapshot = format!("{SENSORTHINGS_HEADER}\n{{\"datastream\":{{}}}}\n");

        for bytes in [snapshot.as_bytes(), SENSORTHINGS_HEADER.as_bytes()] {
            let header = read_header(bytes, SensorThingsHeader::from_line, SensorThingsSnapshotError::MissingHeader).unwrap();

            assert_eq!(header.read(), SensorThingsReadKind::Incremental);
        }
    }

    #[test]
    fn an_ngsi_v2_snapshot_header_is_read_from_the_first_line_with_or_without_a_final_line_break() {
        let snapshot = format!("{NGSI_V2_HEADER}\n{{\"entity\":{{\"id\":\"a\",\"type\":\"T\"}}}}\n");

        for bytes in [snapshot.as_bytes(), NGSI_V2_HEADER.as_bytes()] {
            let header = read_header(bytes, NgsiV2Header::from_line, NgsiV2SnapshotError::MissingHeader).unwrap();

            assert_eq!(header.read(), NgsiV2ReadKind::Incremental);
        }
    }

    #[test]
    fn a_first_line_that_is_no_header_is_refused_with_the_header_expected() {
        let sensorthings = read_header(br#"{"value":[]}"#, SensorThingsHeader::from_line, SensorThingsSnapshotError::MissingHeader).unwrap_err();
        let ngsi_v2 = read_header(br#"[{"id":"a","type":"T"}]"#, NgsiV2Header::from_line, NgsiV2SnapshotError::MissingHeader).unwrap_err();

        assert!(matches!(sensorthings, SensorThingsSnapshotError::MissingHeader));
        assert!(sensorthings.to_string().contains(r#"{"sensorthingsSnapshot":1,"#), "{sensorthings}");
        assert!(matches!(ngsi_v2, NgsiV2SnapshotError::MissingHeader));
        assert!(ngsi_v2.to_string().contains(r#"{"ngsiV2Snapshot":1,"#), "{ngsi_v2}");
    }

    #[test]
    fn a_header_line_past_the_window_is_no_header() {
        let sensorthings = format!("{SENSORTHINGS_HEADER}{}\n", " ".repeat(HEADER_WINDOW));
        let ngsi_v2 = format!("{NGSI_V2_HEADER}{}\n", " ".repeat(HEADER_WINDOW));

        assert!(matches!(
            read_header(sensorthings.as_bytes(), SensorThingsHeader::from_line, SensorThingsSnapshotError::MissingHeader),
            Err(SensorThingsSnapshotError::MissingHeader)
        ));
        assert!(matches!(
            read_header(ngsi_v2.as_bytes(), NgsiV2Header::from_line, NgsiV2SnapshotError::MissingHeader),
            Err(NgsiV2SnapshotError::MissingHeader)
        ));
    }

    #[test]
    fn a_first_line_naming_the_format_only_nested_is_no_header() {
        assert!(matches!(
            read_header(
                br#"{"meta":{"sensorthingsSnapshot":1}}"#,
                SensorThingsHeader::from_line,
                SensorThingsSnapshotError::MissingHeader
            ),
            Err(SensorThingsSnapshotError::MissingHeader)
        ));
        assert!(matches!(
            read_header(br#"{"meta":{"ngsiV2Snapshot":1}}"#, NgsiV2Header::from_line, NgsiV2SnapshotError::MissingHeader),
            Err(NgsiV2SnapshotError::MissingHeader)
        ));
    }

    #[test]
    fn an_unsupported_snapshot_version_is_named() {
        assert!(matches!(
            read_header(
                b"{\"sensorthingsSnapshot\":2}\n",
                SensorThingsHeader::from_line,
                SensorThingsSnapshotError::MissingHeader
            ),
            Err(SensorThingsSnapshotError::UnsupportedVersion { .. })
        ));
        assert!(matches!(
            read_header(b"{\"ngsiV2Snapshot\":2}\n", NgsiV2Header::from_line, NgsiV2SnapshotError::MissingHeader),
            Err(NgsiV2SnapshotError::UnsupportedVersion { .. })
        ));
    }
}
