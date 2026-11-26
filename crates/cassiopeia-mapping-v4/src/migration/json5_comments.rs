use json5format::{Comment, ParsedDocument, Value};

/// Whether the JSON5 text `content` holds a comment, block or line, anywhere: before a value, at the
/// end of its line, or at the end of an object or array. A text that does not parse holds none,
/// since reading it reports the parse failure.
pub(crate) fn has_comments(content: &str) -> bool {
    ParsedDocument::from_str(content, None)
        .is_ok_and(|document| is_comment_among(document.content.trailing_comments()) || document.content.items().any(|item| value_has_comments(&item)))
}

/// Whether any of `comments` is a comment rather than a blank line.
fn is_comment_among(comments: &[Comment]) -> bool {
    comments.iter().any(|comment| !comment.is_break())
}

/// Whether `value`, or any value inside it, carries a comment.
fn value_has_comments(value: &Value) -> bool {
    let comments = value.comments();
    if is_comment_among(comments.before_value()) || comments.end_of_line().is_some() {
        return true;
    }
    match value {
        Value::Primitive { .. } => false,
        Value::Array { val, .. } => is_comment_among(val.trailing_comments()) || val.items().any(|item| value_has_comments(&item)),
        Value::Object { val, .. } => is_comment_among(val.trailing_comments()) || val.properties().any(|property| value_has_comments(&property.value())),
    }
}

#[cfg(test)]
mod tests {
    use crate::migration::json5_comments::has_comments;

    #[test]
    fn a_line_or_block_comment_anywhere_is_found() {
        for content in [
            "// what the case shows\n{ a: 1 }",
            "{ a: 1, // after a value\n}",
            "{ a: { /* inside */ b: 1 } }",
            "{ a: [1, 2 // at the end of an array\n] }",
        ] {
            assert!(has_comments(content), "{content}");
        }
    }

    #[test]
    fn a_document_without_comments_or_one_that_does_not_parse_holds_none() {
        assert!(!has_comments("{\n    a: 1,\n\n    b: \"// not a comment\",\n}"));
        assert!(!has_comments("{ a: "));
    }
}
