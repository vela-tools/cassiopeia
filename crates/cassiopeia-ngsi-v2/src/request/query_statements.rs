use crate::{entity::broker_instant::BrokerInstant, request::seek::seek_statement, selection::query_expression::QueryExpression};

/// The text of a request's `q`: the input's own `expression`, when it has one, then the reader's
/// statement that seeks from `seek`, when it seeks, joined by `;`, which a broker reads as "all of
/// these hold". None when there is neither.
///
/// The reader only appends its statements, so the input's expression is sent as it was written. The
/// text is one query value, encoded as a whole, so the `;` that joins them is encoded with the rest.
#[must_use]
pub fn query_statements(expression: Option<&QueryExpression>, seek: Option<&BrokerInstant>) -> Option<String> {
    match (expression, seek.map(seek_statement)) {
        (None, None) => None,
        (Some(expression), None) => Some(expression.as_str().to_owned()),
        (None, Some(statement)) => Some(statement),
        (Some(expression), Some(statement)) => Some(format!("{expression};{statement}")),
    }
}

#[cfg(test)]
mod tests {
    use crate::{entity::broker_instant::BrokerInstant, request::query_statements::query_statements, selection::query_expression::QueryExpression};
    use pretty_assertions::assert_eq;

    fn expression() -> QueryExpression {
        QueryExpression::try_from("status==active".to_owned()).unwrap()
    }

    fn seek() -> BrokerInstant {
        BrokerInstant::try_from("2026-11-02T08:00:01.000Z").unwrap()
    }

    #[test]
    fn a_seek_statement_follows_the_inputs_expression() {
        assert_eq!(
            query_statements(Some(&expression()), Some(&seek())).as_deref(),
            Some("status==active;dateCreated>=2026-11-02T08:00:01.000Z")
        );
    }

    #[test]
    fn either_statement_stands_alone_without_the_other() {
        assert_eq!(query_statements(Some(&expression()), None).as_deref(), Some("status==active"));
        assert_eq!(query_statements(None, Some(&seek())).as_deref(), Some("dateCreated>=2026-11-02T08:00:01.000Z"));
    }

    #[test]
    fn a_read_without_either_sends_no_q() {
        assert_eq!(query_statements(None, None), None);
    }
}
