//! The text the engine registers a template as: every read beneath a name in the condition of an
//! `{% if %}` or `{% elif %}` made optional, so a member missing at any depth tests false.
//!
//! Tera 2.4 reads a dotted path such as `a.b.c` as one lookup that fails the render when a member
//! before the last is missing (``Field `b` is not defined``), and fails a member read beneath a
//! subscript that reads nothing, as `.c` in `a['k'].c`, the same way. A guard written so that a
//! record without a member gives nothing, such as `{% if attributes.NO2.metadata.TimeInstant %}`,
//! would then fail its template over a record without `NO2`, or over an `NO2` without `metadata`.
//! Tera's optional reads, `?.` and `?[`, give an undefined value beneath an undefined or null one
//! instead of failing, and an undefined value tests false, so every `.` and `[` that reads beneath a
//! name in a condition is written as its optional form. An expression the template prints is left
//! as written, so printing a member the record lacks still fails the template.
//!
//! Only the text the engine registers is rewritten: every check of a template, and every report of
//! its failure, reads it as the author wrote it.

use crate::template::{
    lexer::{Lexeme, LexemeKind, Lexer, Opener},
    splice::{Splice, spliced},
    top_level_names::reads_name,
};
use std::{borrow::Cow, ops::Range};

/// What Tera writes before a `.` or a `[` to make the read optional.
const OPTIONAL: &str = "?";

/// The statement tags whose body is a condition.
const CONDITION_TAGS: [&str; 2] = ["if", "elif"];

/// What the lexemes of a condition read so far end with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// A name, a member, or a subscript of either: what a `.` or a `[` reads beneath.
    Read,
    /// A read and the `?` the author wrote to make the read after it optional.
    Optional,
    /// A `.` beneath a read, whose member comes next.
    Member,
    /// Anything else, which nothing reads beneath.
    Other,
}

/// What a `[` opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bracket {
    /// A subscript of a read, which is itself a read once closed.
    Subscript,
    /// A list, literal or comprehension, which no read is made beneath.
    List,
}

/// `source` with every read beneath a name in the condition of an `{% if %}` or `{% elif %}`
/// statement made optional, so `{% if a.b['c'].d %}` becomes `{% if a?.b?['c']?.d %}`, or `source`
/// itself when it holds no such read.
///
/// A read beneath a name is a `.` or a `[` after a name the condition reads, a member, or a
/// subscript. A name a filter, test, function, keyword argument, or keyword of Tera's syntax stands
/// for reads nothing (see [`reads_name`]). A number's point, a list, a read already optional, and
/// every text outside the conditions are kept as written. A template that does not lex is rewritten
/// as far as it lexes, since registering it reports the rest.
pub(crate) fn with_optional_guard_reads(source: &str) -> Cow<'_, str> {
    let lexemes = Lexer::new(source).map_while(Result::ok).collect::<Vec<Lexeme<'_>>>();
    let splices = conditions(&lexemes)
        .flat_map(|condition| reads_beneath(&lexemes, condition))
        .map(|offset| Splice {
            span: offset..offset,
            replacement: OPTIONAL.to_owned(),
        })
        .collect::<Vec<Splice>>();

    if splices.is_empty() {
        Cow::Borrowed(source)
    } else {
        Cow::Owned(spliced(source, &splices))
    }
}

/// The condition of every `{% if %}` and `{% elif %}` statement of `lexemes`: the indices of the
/// lexemes after its tag, up to the statement's closing delimiter, or to the end of what lexed.
fn conditions(lexemes: &[Lexeme<'_>]) -> impl Iterator<Item = Range<usize>> {
    lexemes.windows(2).enumerate().filter_map(move |(index, pair)| match pair {
        [open, tag] if open.kind == LexemeKind::Open(Opener::Statement) && tag.kind == LexemeKind::Identifier && CONDITION_TAGS.contains(&tag.text) => {
            let start = index + 2;
            let end = lexemes
                .get(start..)
                .and_then(|rest| rest.iter().position(|lexeme| lexeme.kind == LexemeKind::Close))
                .map_or(lexemes.len(), |length| start + length);
            Some(start..end)
        }
        [..] => None,
    })
}

/// The byte offset of every `.` and `[` of `lexemes` that reads beneath a name in `condition`.
fn reads_beneath(lexemes: &[Lexeme<'_>], condition: Range<usize>) -> Vec<usize> {
    let mut offsets = Vec::new();
    let mut ending = Ending::Other;
    let mut brackets = Vec::new();
    for index in condition {
        let lexeme = &lexemes[index];
        ending = match lexeme.kind {
            LexemeKind::Identifier => match ending {
                Ending::Member => Ending::Read,
                Ending::Read | Ending::Optional | Ending::Other if reads_name(lexemes, index) => Ending::Read,
                Ending::Read | Ending::Optional | Ending::Other => Ending::Other,
            },
            LexemeKind::Symbol => match lexeme.text {
                "." => match ending {
                    Ending::Read => {
                        offsets.push(lexeme.offset);
                        Ending::Member
                    }
                    Ending::Optional => Ending::Member,
                    Ending::Member | Ending::Other => Ending::Other,
                },
                "[" => {
                    brackets.push(match ending {
                        Ending::Read => {
                            offsets.push(lexeme.offset);
                            Bracket::Subscript
                        }
                        Ending::Optional => Bracket::Subscript,
                        Ending::Member | Ending::Other => Bracket::List,
                    });
                    Ending::Other
                }
                "]" => match brackets.pop() {
                    Some(Bracket::Subscript) => Ending::Read,
                    Some(Bracket::List) | None => Ending::Other,
                },
                "?" => match ending {
                    Ending::Read => Ending::Optional,
                    Ending::Optional | Ending::Member | Ending::Other => Ending::Other,
                },
                _other => Ending::Other,
            },
            LexemeKind::Open(_) | LexemeKind::Close | LexemeKind::Number | LexemeKind::StringLiteral => Ending::Other,
        };
    }
    offsets
}

#[cfg(test)]
mod tests {
    use crate::template::{guard_reads::with_optional_guard_reads, runner::TemplateRunner};
    use pretty_assertions::assert_eq;
    use std::{borrow::Cow, sync::Arc};

    /// Templates whose conditions read beneath a name, each with the text the engine registers.
    const REWRITTEN: [(&str, &str); 15] = [
        // Every member beneath a name.
        ("{% if a.b.c %}y{% else %}n{% endif %}", "{% if a?.b?.c %}y{% else %}n{% endif %}"),
        (
            "{% if attributes.NO2.metadata.TimeInstant %}x{% endif %}",
            "{% if attributes?.NO2?.metadata?.TimeInstant %}x{% endif %}",
        ),
        // A subscript, a member beneath it, and a read inside it.
        ("{% if a['k-1'].c %}y{% endif %}", "{% if a?['k-1']?.c %}y{% endif %}"),
        ("{% if rows[0][1].x %}y{% endif %}", "{% if rows?[0]?[1]?.x %}y{% endif %}"),
        ("{% if a[b.c] %}y{% endif %}", "{% if a?[b?.c] %}y{% endif %}"),
        // An `elif` as an `if`, the expressions they guard as written.
        (
            "{% if a.x %}{{ a.x.v }}{% elif a.y %}{{ a.y.v }}{% endif %}",
            "{% if a?.x %}{{ a.x.v }}{% elif a?.y %}{{ a.y.v }}{% endif %}",
        ),
        // Every name a condition reads, filters, tests, and their arguments' names as written.
        (
            "{%- if not a.b and c.d is matching(pat='^x.y') or e.f | length > g.h -%}y{%- endif -%}",
            "{%- if not a?.b and c?.d is matching(pat='^x.y') or e?.f | length > g?.h -%}y{%- endif -%}",
        ),
        (
            "{% if s.t is starting_with(pat=p.q) %}y{% endif %}",
            "{% if s?.t is starting_with(pat=p?.q) %}y{% endif %}",
        ),
        // A read the author made optional as written, and the reads beneath it made optional.
        ("{% if a?.b.c %}y{% endif %}", "{% if a?.b?.c %}y{% endif %}"),
        ("{% if a?['k'].c %}y{% endif %}", "{% if a?['k']?.c %}y{% endif %}"),
        // A read in parentheses, whose subscript after them is no read beneath a name.
        ("{% if (a.b)['k'] %}y{% endif %}", "{% if (a?.b)['k'] %}y{% endif %}"),
        // The reads of a conditional expression and of a list comprehension.
        ("{% if a.b if c.d else e.f %}y{% endif %}", "{% if a?.b if c?.d else e?.f %}y{% endif %}"),
        ("{% if [x.y for x in xs] %}y{% endif %}", "{% if [x?.y for x in xs] %}y{% endif %}"),
        // The loop variable, which Tera reads optionally too.
        (
            "{% for x in xs %}{% if loop.first %}y{% endif %}{% endfor %}",
            "{% for x in xs %}{% if loop?.first %}y{% endif %}{% endfor %}",
        ),
        // A read with whitespace before its `.` and its `[`.
        ("{% if a . b [0] %}y{% endif %}", "{% if a ?. b ?[0] %}y{% endif %}"),
    ];

    /// Templates the rewrite gives back as written: a condition that reads nothing beneath a name,
    /// and text outside a condition.
    const KEPT: [&str; 11] = [
        "{% if a == 'x.y[0]' %}y{% endif %}",
        "{% if n > 1.5 %}y{% endif %}",
        "{% if c in ['a', 'b'] %}y{% endif %}",
        "{% if [1, 2][0] %}y{% endif %}",
        "{% if 'abc'[0] %}y{% endif %}",
        "{% if a is not defined [0] %}y{% endif %}",
        "{% if a not in b %}y{% endif %}",
        "{{ a.b.c }}",
        "{% for x in a.b %}{{ x.y }}{% endfor %}",
        "{% set v = a.b %}{{ v }}",
        "{# {% if a.b %} #}{% raw %}{% if a.b %}{% endraw %}{{ a.b if c.d else e }}",
    ];

    fn guarded(source: &str) -> String {
        with_optional_guard_reads(source).into_owned()
    }

    #[test]
    fn every_read_beneath_a_name_in_a_condition_is_made_optional() {
        for (source, rewritten) in REWRITTEN {
            assert_eq!(guarded(source), rewritten, "{source}");
        }
    }

    #[test]
    fn a_condition_reading_nothing_beneath_a_name_and_text_outside_a_condition_are_kept() {
        for source in KEPT {
            assert_eq!(guarded(source), source);
        }
    }

    #[test]
    fn the_engine_accepts_every_template_as_rewritten() {
        let mut runner = TemplateRunner::new();
        let engine = Arc::make_mut(runner.engine());

        for source in REWRITTEN.map(|(source, _)| source).into_iter().chain(KEPT) {
            assert!(engine.add_raw_template("t", &guarded(source)).is_ok(), "{source}");
        }
    }

    #[test]
    fn a_template_without_a_read_beneath_a_name_in_a_condition_is_given_back_as_it_is() {
        for source in ["{% if a %}{{ a.b }}{% endif %}", "Station-{{ id | upper }}"] {
            assert!(matches!(with_optional_guard_reads(source), Cow::Borrowed(text) if text == source), "{source}");
        }
    }

    #[test]
    fn a_condition_that_does_not_close_is_rewritten_as_far_as_it_lexes() {
        assert_eq!(guarded("{% if a.b"), "{% if a?.b");
    }
}
