use crate::{settings::incremental_read::IncrementalRead, snapshot::read_kind::ReadKind};
use cassiopeia_cursor_store::cursor_name::CursorName;
use serde::{Deserialize, Serialize};
use strum::Display;

/// Which entities a read of a broker takes in each cycle.
#[derive(Debug, Clone, PartialEq, Eq, Default, Display, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
pub enum ReadMode {
    /// Every selected entity, written `"current"`.
    #[default]
    Current,
    /// The selected entities modified since the last successful cycle, resumed from the position a
    /// cursor keeps, written `{ incremental: { ... } }`.
    Incremental(IncrementalRead),
}

impl ReadMode {
    /// The kind of read this mode is, as its snapshot's header states it.
    #[must_use]
    pub const fn kind(&self) -> ReadKind {
        match self {
            ReadMode::Current => ReadKind::Current,
            ReadMode::Incremental(_) => ReadKind::Incremental,
        }
    }

    /// The cursor an incremental read keeps its position in; `None` for a current read, which keeps
    /// none.
    #[must_use]
    pub fn cursor(&self) -> Option<&CursorName> {
        match self {
            ReadMode::Incremental(read) => Some(read.cursor()),
            ReadMode::Current => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{settings::read_mode::ReadMode, snapshot::read_kind::ReadKind};
    use cassiopeia_cursor_store::cursor_name::CursorName;
    use pretty_assertions::assert_eq;

    fn read(json: &str) -> Result<ReadMode, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn a_current_read_is_written_current_and_states_a_current_snapshot() {
        let read = read(r#""current""#).unwrap();

        assert_eq!(read, ReadMode::Current);
        assert_eq!(read, ReadMode::default());
        assert_eq!(read.kind(), ReadKind::Current);
        assert_eq!(serde_json::to_string(&read).unwrap(), r#""current""#);
    }

    #[test]
    fn an_incremental_read_states_an_incremental_snapshot_and_names_its_cursor() {
        let read = read(r#"{"incremental": {"cursor": "madrid-air"}}"#).unwrap();

        assert_eq!(read.kind(), ReadKind::Incremental);
        assert_eq!(read.to_string(), "incremental");
        assert_eq!(read.cursor().map(CursorName::as_str), Some("madrid-air"));
    }

    #[test]
    fn a_current_read_names_no_cursor() {
        assert_eq!(ReadMode::Current.cursor(), None);
    }

    #[test]
    fn an_unknown_or_incomplete_read_is_refused() {
        for json in [
            r#""latest""#,
            r#""incremental""#,
            r#"{"incremental": {}}"#,
            r#"{"incremental": {"cursor": "a", "lookback": "8d"}}"#,
            r#"{"range": {"last": "1h"}}"#,
        ] {
            assert!(read(json).is_err(), "{json}");
        }
    }
}
