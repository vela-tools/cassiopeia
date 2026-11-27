use crate::shared_record::SharedRecord;
use cassiopeia_mapping::template::record_bindings::RecordBindings;
use getset::Getters;

/// One record a fragment keeps for its entity template, with what the record binds the template's
/// templates to read beside it.
#[derive(Debug, Clone, PartialEq, Getters)]
#[getset(get = "pub")]
pub struct KeptRecord {
    /// The source record, exactly as the source gave it.
    record: SharedRecord,
    /// What the record binds the template to read beside it.
    bindings: RecordBindings,
}

impl KeptRecord {
    /// Pairs `record` with what it binds.
    #[must_use]
    pub const fn new(record: SharedRecord, bindings: RecordBindings) -> KeptRecord {
        KeptRecord { record, bindings }
    }

    /// The record `record`, binding nothing beside it.
    #[must_use]
    pub const fn unbound(record: SharedRecord) -> KeptRecord {
        KeptRecord::new(record, RecordBindings::none())
    }
}

#[cfg(test)]
mod tests {
    use crate::kept_record::KeptRecord;
    use cassiopeia_mapping::template::record_bindings::RecordBindings;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn an_unbound_record_binds_nothing() {
        let kept = KeptRecord::unbound(json!({"a": 1}).into());

        assert_eq!(**kept.record(), json!({"a": 1}));
        assert_eq!(kept.bindings(), &RecordBindings::none());
    }
}
