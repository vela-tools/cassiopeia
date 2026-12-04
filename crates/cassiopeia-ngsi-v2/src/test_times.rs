//! What the vocabulary's tests share: an instant written in RFC 3339, and the span of an incremental
//! read that ends at the start of the cycle the request tests read in, 2026-12-02T10:00:00Z.

use crate::request::{modified_range::ModifiedRange, read_span::ReadSpan};
use chrono::{DateTime, Utc};

/// The instant `text` names.
pub(crate) fn instant(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text).unwrap().to_utc()
}

/// The span of an incremental read from `start`, when it is given, to 2026-12-02T10:00:00Z.
pub(crate) fn modified(start: Option<&str>) -> ReadSpan {
    ReadSpan::Modified(ModifiedRange::new(start.map(instant), instant("2026-12-02T10:00:00Z")))
}
