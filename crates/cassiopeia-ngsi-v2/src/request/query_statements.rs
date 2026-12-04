use crate::{
    entity::broker_instant::BrokerInstant,
    request::{read_span::ReadSpan, seek::seek_statement},
    selection::query_expression::QueryExpression,
};

/// The text of a request's `q`: the input's own `expression`, when it has one, then the reader's
/// statement that seeks by the key of `span` from `seek`, when it seeks, then the statement that ends
/// `span`, when it ends, joined by `;`, which a broker reads as "all of these hold". None when there
/// is none of them.
///
/// The reader only appends its statements, so the input's expression is sent as it was written. The
/// text is one query value, encoded as a whole, so the `;` that joins them is encoded with the rest.
#[must_use]
pub fn query_statements(expression: Option<&QueryExpression>, span: &ReadSpan, seek: Option<&BrokerInstant>) -> Option<String> {
    let statements = [
        // The statements are joined into one text, while the selection keeps its expression.
        expression.map(|expression| expression.as_str().to_owned()),
        seek.map(|from| seek_statement(span.key(), from)),
        span.end_statement(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    (!statements.is_empty()).then(|| statements.join(";"))
}

#[cfg(test)]
mod tests {
    use crate::{
        entity::broker_instant::BrokerInstant,
        request::{query_statements::query_statements, read_span::ReadSpan},
        selection::query_expression::QueryExpression,
        test_times::modified,
    };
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
            query_statements(Some(&expression()), &ReadSpan::Created, Some(&seek())).as_deref(),
            Some("status==active;dateCreated>=2026-11-02T08:00:01.000Z")
        );
    }

    #[test]
    fn either_statement_stands_alone_without_the_other() {
        assert_eq!(
            query_statements(Some(&expression()), &ReadSpan::Created, None).as_deref(),
            Some("status==active")
        );
        assert_eq!(
            query_statements(None, &ReadSpan::Created, Some(&seek())).as_deref(),
            Some("dateCreated>=2026-11-02T08:00:01.000Z")
        );
    }

    #[test]
    fn a_read_without_either_sends_no_q() {
        assert_eq!(query_statements(None, &ReadSpan::Created, None), None);
    }

    #[test]
    fn the_end_of_an_incremental_read_follows_the_expression_and_the_seek() {
        let from = BrokerInstant::try_from("2026-12-02T09:58:10.004Z").unwrap();

        assert_eq!(
            query_statements(Some(&expression()), &modified(None), Some(&from)).as_deref(),
            Some("status==active;dateModified>=2026-12-02T09:58:10.004Z;dateModified<2026-12-02T10:00:00Z")
        );
        assert_eq!(
            query_statements(None, &modified(None), None).as_deref(),
            Some("dateModified<2026-12-02T10:00:00Z")
        );
    }
}
