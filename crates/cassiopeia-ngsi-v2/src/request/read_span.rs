use crate::{
    entity::broker_instant::BrokerInstant,
    paging::page_position::PagePosition,
    request::{modified_range::ModifiedRange, seek_key::SeekKey},
};
use cassiopeia_time_point::instant_text::instant_text;

/// What one read of a broker covers, and so the key it orders, seeks and bounds by.
///
/// Both reads page the same way, by seeking from the key of the last entity of each full page; they
/// differ only in the key and in the bounds the first request starts from and every request ends at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadSpan {
    /// Every selected entity, by creation time, unbounded: a current read.
    Created,
    /// The selected entities modified within the range, by modification time: an incremental read.
    Modified(ModifiedRange),
}

impl ReadSpan {
    /// The builtin attribute the read orders, seeks and bounds by.
    #[must_use]
    pub const fn key(&self) -> SeekKey {
        match self {
            ReadSpan::Created => SeekKey::DateCreated,
            ReadSpan::Modified(_) => SeekKey::DateModified,
        }
    }

    /// Where the read's first request starts: from the range's start when it has one, so a first
    /// page whose every key equals the start is followed by the same request with an offset, as a
    /// page that sits in the instant sought from is; from nothing otherwise.
    #[must_use]
    pub fn first_position(&self) -> PagePosition {
        match self {
            ReadSpan::Modified(range) => PagePosition::new(range.start().map(BrokerInstant::stated), 0),
            ReadSpan::Created => PagePosition::default(),
        }
    }

    /// The `q` statement every request of the read ends with: the entities modified before the
    /// range's end, for an incremental read; none for a current read.
    #[must_use]
    pub fn end_statement(&self) -> Option<String> {
        match self {
            ReadSpan::Modified(range) => Some(format!("{}<{}", self.key().builtin(), instant_text(range.end()))),
            ReadSpan::Created => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        entity::broker_instant::BrokerInstant,
        paging::page_position::PagePosition,
        request::{read_span::ReadSpan, seek_key::SeekKey},
        test_times::modified,
    };
    use pretty_assertions::assert_eq;

    #[test]
    fn a_current_read_starts_from_nothing_by_creation_time_and_ends_nowhere() {
        assert_eq!(ReadSpan::Created.key(), SeekKey::DateCreated);
        assert_eq!(ReadSpan::Created.first_position(), PagePosition::default());
        assert_eq!(ReadSpan::Created.end_statement(), None);
    }

    #[test]
    fn an_incremental_read_seeks_from_its_start_by_modification_time_and_ends_at_its_end() {
        let span = modified(Some("2026-12-02T09:57:10Z"));

        assert_eq!(span.key(), SeekKey::DateModified);
        assert_eq!(span.first_position().seek().map(BrokerInstant::text), Some("2026-12-02T09:57:10Z"));
        assert_eq!(span.first_position().offset(), 0);
        assert_eq!(span.end_statement().as_deref(), Some("dateModified<2026-12-02T10:00:00Z"));
    }

    #[test]
    fn an_incremental_read_without_a_start_seeks_from_nothing() {
        assert_eq!(modified(None).first_position(), PagePosition::default());
    }
}
