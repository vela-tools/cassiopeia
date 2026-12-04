use crate::entity::{broker_instant::BrokerInstant, builtin_attribute::BuiltinAttribute};

/// The `q` statement that seeks from `from`: the entities created at or after it.
///
/// The instant is written as the broker wrote it, so nothing is lost to rewriting it. A broker
/// filters by the builtin `dateCreated` even when it serves a user's attribute of that name in its
/// place.
#[must_use]
pub fn seek_statement(from: &BrokerInstant) -> String {
    format!("{}>={}", BuiltinAttribute::DateCreated, from.text())
}

#[cfg(test)]
mod tests {
    use crate::{entity::broker_instant::BrokerInstant, request::seek::seek_statement};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_seek_statement_stands_alone_without_an_expression() {
        let from = BrokerInstant::try_from("2026-11-02T08:00:01.000Z").unwrap();

        assert_eq!(seek_statement(&from), "dateCreated>=2026-11-02T08:00:01.000Z");
    }

    #[test]
    fn the_seek_instant_is_written_as_the_broker_wrote_it() {
        let from = BrokerInstant::try_from("2026-11-02T08:00:01.00Z").unwrap();

        assert_eq!(seek_statement(&from), "dateCreated>=2026-11-02T08:00:01.00Z");
    }
}
