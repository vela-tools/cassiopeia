//! Spans of a template's text replaced, for the rewrites that hand the engine, or a later step, a
//! text other than the one the author wrote.

use std::ops::Range;

/// The text of one span of a template, replaced.
pub(crate) struct Splice {
    /// The byte offsets of the span.
    pub(crate) span: Range<usize>,
    /// The text written in its place.
    pub(crate) replacement: String,
}

/// `text` with each of `splices`, ordered and apart, written in place of its span.
pub(crate) fn spliced(text: &str, splices: &[Splice]) -> String {
    let mut rewritten = String::with_capacity(text.len());
    let mut copied = 0;
    for splice in splices {
        rewritten.push_str(&text[copied..splice.span.start]);
        rewritten.push_str(&splice.replacement);
        copied = splice.span.end;
    }
    rewritten.push_str(&text[copied..]);
    rewritten
}

#[cfg(test)]
mod tests {
    use crate::template::splice::{Splice, spliced};
    use pretty_assertions::assert_eq;

    #[test]
    fn each_span_is_replaced_and_an_empty_span_takes_an_insertion() {
        let splices = [
            Splice {
                span: 1..3,
                replacement: "X".to_owned(),
            },
            Splice {
                span: 4..4,
                replacement: "?".to_owned(),
            },
        ];

        assert_eq!(spliced("abcdef", &splices), "aXd?ef");
    }

    #[test]
    fn no_splice_gives_the_text_as_it_is() {
        assert_eq!(spliced("{{ a }}", &[]), "{{ a }}");
    }
}
