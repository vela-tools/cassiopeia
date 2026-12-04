use serde::{Deserialize, Serialize};
use strum::{Display, EnumString};

/// Which entities a read of a broker took, as a snapshot's header records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Display, EnumString)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
pub enum ReadKind {
    /// Every entity the read selected.
    Current,
    /// The entities that changed since the last read, resumed from a saved cursor.
    Incremental,
}

#[cfg(test)]
mod tests {
    use crate::snapshot::read_kind::ReadKind;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_read_kind_is_written_in_kebab_case() {
        assert_eq!(ReadKind::Incremental.to_string(), "incremental");
        assert_eq!(serde_json::to_string(&ReadKind::Current).unwrap(), r#""current""#);
        assert_eq!(serde_json::from_str::<ReadKind>(r#""incremental""#).unwrap(), ReadKind::Incremental);
    }
}
