use crate::{entity::broker_instant::BrokerInstant, request::seek_key::SeekKey};

/// The `q` statement that seeks by `key` from `from`: the entities whose `key` is at or after it.
///
/// The instant is written as the broker wrote it, so nothing is lost to rewriting it, or as the read
/// wrote it when it is the start of the read's range. A broker filters by the builtin even when it
/// serves a user's attribute of that name in its place.
#[must_use]
pub fn seek_statement(key: SeekKey, from: &BrokerInstant) -> String {
    format!("{}>={}", key.builtin(), from.text())
}

#[cfg(test)]
mod tests {
    use crate::{
        entity::broker_instant::BrokerInstant,
        request::{seek::seek_statement, seek_key::SeekKey},
    };
    use pretty_assertions::assert_eq;

    #[test]
    fn a_seek_statement_stands_alone_without_an_expression() {
        let from = BrokerInstant::try_from("2026-11-02T08:00:01.000Z").unwrap();

        assert_eq!(seek_statement(SeekKey::DateCreated, &from), "dateCreated>=2026-11-02T08:00:01.000Z");
    }

    #[test]
    fn the_seek_instant_is_written_as_the_broker_wrote_it() {
        let from = BrokerInstant::try_from("2026-11-02T08:00:01.00Z").unwrap();

        assert_eq!(seek_statement(SeekKey::DateCreated, &from), "dateCreated>=2026-11-02T08:00:01.00Z");
    }

    #[test]
    fn an_incremental_read_seeks_by_its_modification_time() {
        let from = BrokerInstant::try_from("2026-12-02T09:58:10.004Z").unwrap();

        assert_eq!(seek_statement(SeekKey::DateModified, &from), "dateModified>=2026-12-02T09:58:10.004Z");
    }
}
