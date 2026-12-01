//! Rewrites of a template's text that keep what it means: a filter appended to its one expression,
//! a raw insertion marked on every expression, the names and filters it reads renamed, and one
//! argument of a renamed filter negated.
//!
//! Each rewrite reads the template through the crate's lexer, so text inside string literals,
//! comments and raw blocks is never taken for a name, a filter or an expression. A template that does
//! not lex is rewritten as far as it lexes, since compiling it reports the rest.

use crate::template::{
    TemplateSource,
    filter::direct_filter::DirectFilter,
    filter_application::applied_filters,
    filter_call::{ArgumentValue, filter_calls, unquoted},
    lexer::{Lexeme, LexemeKind, Lexer, Opener},
    resolver::RECORD_VARIABLE,
    top_level_names::{bound_names, reads_name},
    trailing_filter::TrailingFilter,
};
use std::ops::Range;

/// The engine's filter that inserts a value as it is.
const SAFE: &str = "safe";

/// The words of Tera's own syntax that join, negate or test operands, all of which bind looser than
/// a filter.
const OPERATOR_WORDS: [&str; 7] = ["and", "or", "not", "in", "is", "if", "else"];

/// The text of one span of a template, replaced.
struct Splice {
    /// The byte offsets of the span.
    span: Range<usize>,
    /// The text written in its place.
    replacement: String,
}

/// `text` with each of `splices`, ordered and apart, written in place of its span.
fn spliced(text: &str, splices: &[Splice]) -> String {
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

/// The lexemes of `text` up to the first it cannot lex.
fn lexed(text: &str) -> Vec<Lexeme<'_>> {
    Lexer::new(text).map_while(Result::ok).collect()
}

/// Whether the body `inner` of an expression is one operand a filter applies to whole: a path, a
/// literal, a call or a chain of filters, with no operator outside brackets that a filter would bind
/// tighter than.
fn is_one_operand(inner: &[Lexeme<'_>]) -> bool {
    let mut depth = 0_usize;
    inner.iter().all(|lexeme| match lexeme.kind {
        LexemeKind::Symbol => match lexeme.text {
            "(" | "[" | "{" => {
                depth += 1;
                true
            }
            ")" | "]" | "}" => {
                depth = depth.saturating_sub(1);
                true
            }
            "." | "|" => true,
            _other => depth > 0,
        },
        LexemeKind::Identifier => depth > 0 || !OPERATOR_WORDS.contains(&lexeme.text),
        LexemeKind::Number | LexemeKind::StringLiteral => true,
        LexemeKind::Open(_) | LexemeKind::Close => false,
    })
}

/// Whether the body `inner` of an expression ends in `| safe`.
fn ends_in_safe(inner: &[Lexeme<'_>]) -> bool {
    matches!(inner, [.., pipe, name] if pipe.is_symbol("|") && name.kind == LexemeKind::Identifier && name.text == SAFE)
}

/// The lexemes of `text` when it is exactly one `{{ }}` expression with nothing around it: its
/// opening delimiter, the lexemes of its body, and its closing delimiter.
fn one_expression(text: &str) -> Option<(Lexeme<'_>, Vec<Lexeme<'_>>, Lexeme<'_>)> {
    let mut lexemes = Lexer::new(text).collect::<Result<Vec<Lexeme<'_>>, _>>().ok()?;
    let close = lexemes.pop()?;
    let open = (!lexemes.is_empty()).then(|| lexemes.remove(0))?;
    let one = open.kind == LexemeKind::Open(Opener::Expression)
        && open.offset == 0
        && close.kind == LexemeKind::Close
        && close.end() == text.len()
        && !lexemes.is_empty()
        && lexemes.iter().all(|lexeme| !matches!(lexeme.kind, LexemeKind::Open(_) | LexemeKind::Close));
    one.then_some((open, lexemes, close))
}

/// Whether `source` is exactly one `{{ }}` expression with nothing around it, such as
/// `{{ x | lower }}`.
#[must_use]
pub fn is_one_expression(source: &TemplateSource) -> bool {
    one_expression(source.as_str()).is_some()
}

/// `source` with `filter` applied to the value of its one expression, or `None` when it is not
/// exactly one `{{ }}` expression with nothing around it.
///
/// The filter is appended to the expression, as in `{{ x | lower | tokens }}`; an expression whose
/// value an operator computes is parenthesised first, since a filter binds tighter than an operator:
/// `{{ (a ~ b) | as_string }}`.
#[must_use]
pub fn with_trailing_filter(source: &TemplateSource, filter: impl Into<TrailingFilter>) -> Option<TemplateSource> {
    let filter = filter.into();
    let text = source.as_str();
    let (open, inner, close) = one_expression(text)?;
    let body = text[open.end()..close.offset].trim();
    let filtered = if is_one_operand(&inner) {
        format!("{body} | {filter}")
    } else {
        format!("({body}) | {filter}")
    };
    Some(TemplateSource::new(format!("{} {filtered} {}", open.text, close.text)))
}

/// `source` with `| safe` appended to every `{{ }}` expression that does not already end in it, so
/// a URI template inserts each value raw, as in `Station-{{ id | safe }}`.
///
/// The filter is appended as the classification of a URI template strips it, so the expression it
/// strips it from is the one written here, whatever space it holds: `{{x}}` gives `{{x | safe}}`.
#[must_use]
pub fn with_safe_expressions(source: &TemplateSource) -> TemplateSource {
    let text = source.as_str();
    let lexemes = lexed(text);
    let mut splices = Vec::new();
    let mut index = 0;
    while let Some(lexeme) = lexemes.get(index) {
        let closes = lexemes
            .get(index + 1..)
            .and_then(|rest| rest.iter().position(|lexeme| lexeme.kind == LexemeKind::Close));
        match (lexeme.kind, closes) {
            (LexemeKind::Open(Opener::Expression), Some(length)) => {
                let close = &lexemes[index + 1 + length];
                if !ends_in_safe(&lexemes[index + 1..index + 1 + length]) {
                    // The filter goes right after the body, before the space that closes it, so stripping
                    // it again, with the space before its pipe, gives back the expression as written.
                    let body_end = text[..close.offset].trim_end().len();
                    splices.push(Splice {
                        span: body_end..body_end,
                        replacement: format!(" | {SAFE}"),
                    });
                }
                index += length + 2;
            }
            (LexemeKind::Open(_) | LexemeKind::Close | LexemeKind::Identifier | LexemeKind::Number | LexemeKind::StringLiteral | LexemeKind::Symbol, _) => {
                index += 1;
            }
        }
    }
    TemplateSource::new(spliced(text, &splices))
}

/// `source` with every name it reads at its top level written as `rename` gives it, and every name
/// `rename` gives nothing for kept.
///
/// A name read beneath another, such as `ids` in `{{ this.ids }}`, and a variable the template binds
/// itself, such as the loop variable of `{% for ids in rows %}`, is no read of the name (see
/// [`top_level_names`](crate::template::top_level_names::top_level_names)) and is kept.
#[must_use]
pub fn renamed_reads(source: &TemplateSource, rename: impl Fn(&str) -> Option<String>) -> TemplateSource {
    let text = source.as_str();
    let lexemes = lexed(text);
    let bound = bound_names(&lexemes);
    let mut splices = Vec::new();
    let mut in_body = false;
    for (index, lexeme) in lexemes.iter().enumerate() {
        match lexeme.kind {
            LexemeKind::Open(_) => in_body = true,
            LexemeKind::Close => in_body = false,
            LexemeKind::Identifier if in_body && reads_name(&lexemes, index) && !bound.contains(&lexeme.text) => {
                if let Some(replacement) = rename(lexeme.text) {
                    splices.push(Splice {
                        span: lexeme.offset..lexeme.end(),
                        replacement,
                    });
                }
            }
            LexemeKind::Identifier | LexemeKind::Number | LexemeKind::StringLiteral | LexemeKind::Symbol => {}
        }
    }
    TemplateSource::new(spliced(text, &splices))
}

/// `source` with every application of the filter `from`, after a `|` or opening a
/// `{% filter %}` section, applying `to` instead. A name `from` that reads a field is kept.
#[must_use]
pub fn renamed_filter(source: &TemplateSource, from: &str, to: DirectFilter) -> TemplateSource {
    let text = source.as_str();
    let lexemes = lexed(text);
    let splices = applied_filters(&lexemes)
        .map(|index| &lexemes[index])
        .filter(|name| name.text == from)
        .map(|name| Splice {
            span: name.offset..name.end(),
            replacement: to.to_string(),
        })
        .collect::<Vec<Splice>>();
    TemplateSource::new(spliced(text, &splices))
}

/// `source` with every application of the filter `from` applying `to` instead, the value of its
/// argument `argument` negated, and `argument` given as `-absent` where the call does not give it.
///
/// A number literal, or text holding a whole number, is negated as a literal, so `seconds=20`
/// becomes `seconds=-20` and `seconds=-20` becomes `seconds=20`. Any other value `v` is written
/// `-(v)`, which negates it when the template renders. The call's other arguments are kept as
/// written.
#[must_use]
pub fn renamed_filter_negating(source: &TemplateSource, from: &str, to: &str, argument: &str, absent: i64) -> TemplateSource {
    let text = source.as_str();
    let lexemes = lexed(text);
    let mut splices = Vec::new();
    for call in filter_calls(&lexemes, from) {
        splices.push(Splice {
            span: call.name.offset..call.name.end(),
            replacement: to.to_owned(),
        });
        match (call.argument(argument), call.open) {
            (Some(given), _) => {
                let (start, end) = (given.span.start, given.span.end);
                splices.push(Splice {
                    span: start..end,
                    replacement: negated(given.value, &text[start..end]),
                });
            }
            (None, Some(open)) => splices.push(Splice {
                span: open.end()..open.end(),
                replacement: format!("{argument}={}{}", absent.saturating_neg(), if call.arguments.is_empty() { "" } else { ", " }),
            }),
            (None, None) => splices.push(Splice {
                span: call.name.end()..call.name.end(),
                replacement: format!("({argument}={})", absent.saturating_neg()),
            }),
        }
    }
    TemplateSource::new(spliced(text, &splices))
}

/// The negation of an argument value `value`, written as `written`.
fn negated(value: ArgumentValue<'_>, written: &str) -> String {
    match value {
        ArgumentValue::Number { negative: false, digits } => format!("-{digits}"),
        ArgumentValue::Number { negative: true, digits } => digits.to_owned(),
        ArgumentValue::Text(quoted) => unquoted(quoted)
            .trim()
            .parse::<i64>()
            .ok()
            .and_then(i64::checked_neg)
            .map_or_else(|| format!("-({written})"), |whole| whole.to_string()),
        ArgumentValue::Expression => format!("-({written})"),
    }
}

/// `source` with every read of the record's column `column` through the record, `this[<column>]`
/// or `this['<column>']`, written as `replacement`, such as `{{ this[0] | upper }}` as
/// `{{ item | upper }}`.
#[must_use]
pub fn renamed_record_column(source: &TemplateSource, column: usize, replacement: &str) -> TemplateSource {
    let text = source.as_str();
    let lexemes = lexed(text);
    let column_text = column.to_string();
    let names_column = |key: &Lexeme<'_>| match key.kind {
        // Tera reads the digits as an integer, so `this[007]` reads column 7.
        LexemeKind::Number => key.text.parse::<usize>().is_ok_and(|index| index == column),
        LexemeKind::StringLiteral => key.text.get(1..key.text.len().saturating_sub(1)) == Some(column_text.as_str()),
        LexemeKind::Open(_) | LexemeKind::Close | LexemeKind::Identifier | LexemeKind::Symbol => false,
    };
    let mut splices = Vec::new();
    let mut in_body = false;
    for (index, lexeme) in lexemes.iter().enumerate() {
        match lexeme.kind {
            LexemeKind::Open(_) => in_body = true,
            LexemeKind::Close => in_body = false,
            LexemeKind::Identifier if in_body && lexeme.text == RECORD_VARIABLE && reads_name(&lexemes, index) => {
                if let Some([open, key, close]) = lexemes.get(index + 1..index + 4)
                    && open.is_symbol("[")
                    && lexeme.touches(open)
                    && names_column(key)
                    && close.is_symbol("]")
                {
                    splices.push(Splice {
                        span: lexeme.offset..close.end(),
                        replacement: replacement.to_owned(),
                    });
                }
            }
            LexemeKind::Identifier | LexemeKind::Number | LexemeKind::StringLiteral | LexemeKind::Symbol => {}
        }
    }
    TemplateSource::new(spliced(text, &splices))
}

#[cfg(test)]
mod tests {
    use crate::template::{
        TemplateSource,
        filter::{direct_filter::DirectFilter, time_filter::TimeFilter},
        source_rewrite::{
            is_one_expression,
            renamed_filter,
            renamed_filter_negating,
            renamed_reads,
            renamed_record_column,
            with_safe_expressions,
            with_trailing_filter,
        },
        trailing_filter::TrailingFilter,
    };
    use pretty_assertions::assert_eq;

    fn filtered(text: &str, filter: impl Into<TrailingFilter>) -> Option<String> {
        with_trailing_filter(&TemplateSource::new(text), filter).map(|source| source.as_str().to_owned())
    }

    fn safe(text: &str) -> String {
        with_safe_expressions(&TemplateSource::new(text)).as_str().to_owned()
    }

    fn reads(text: &str) -> String {
        renamed_reads(&TemplateSource::new(text), |name| {
            ["ids", "item"].contains(&name).then(|| format!("this['{name}']"))
        })
        .as_str()
        .to_owned()
    }

    fn json_decode_renamed(text: &str) -> String {
        renamed_filter(&TemplateSource::new(text), "json_decode", DirectFilter::AsJson)
            .as_str()
            .to_owned()
    }

    /// `text` with `subtract` applying `shift` instead, its `seconds` negated, and `seconds=0`
    /// given where a call gives none.
    fn negated(text: &str) -> String {
        renamed_filter_negating(&TemplateSource::new(text), "subtract", "shift", "seconds", 0)
            .as_str()
            .to_owned()
    }

    fn first_column_as_item(text: &str) -> String {
        renamed_record_column(&TemplateSource::new(text), 0, "item").as_str().to_owned()
    }

    #[test]
    fn a_filter_is_appended_to_the_one_expression_of_a_template() {
        assert_eq!(filtered("{{ x }}", DirectFilter::AsInteger).as_deref(), Some("{{ x | as_integer }}"));
        assert_eq!(filtered("{{ x | lower }}", DirectFilter::Tokens).as_deref(), Some("{{ x | lower | tokens }}"));
        assert_eq!(filtered("{{ t }}", TimeFilter::AsDatetime).as_deref(), Some("{{ t | as_datetime }}"));
    }

    #[test]
    fn an_expression_an_operator_computes_is_parenthesised_before_the_filter() {
        assert_eq!(filtered("{{ a ~ b }}", DirectFilter::AsString).as_deref(), Some("{{ (a ~ b) | as_string }}"));
        assert_eq!(
            filtered("{{ x | default(value=1) }}", DirectFilter::AsInteger).as_deref(),
            Some("{{ x | default(value=1) | as_integer }}")
        );
    }

    #[test]
    fn a_template_that_is_not_one_expression_takes_no_trailing_filter() {
        assert_eq!(filtered("a {{ x }}", DirectFilter::AsInteger), None);
        assert_eq!(filtered("{% if a %}{{ a }}{% endif %}", DirectFilter::AsInteger), None);
    }

    #[test]
    fn only_one_expression_with_nothing_around_it_is_one_expression() {
        assert!(is_one_expression(&TemplateSource::new("{{ x | lower }}")));
        for text in ["a {{ x }}", "{{ a }}{{ b }}", "{% if a %}{{ a }}{% endif %}", "plain", "{{ x"] {
            assert!(!is_one_expression(&TemplateSource::new(text)), "{text}");
        }
    }

    #[test]
    fn every_expression_is_marked_safe_once() {
        assert_eq!(safe("Station-{{ id }}"), "Station-{{ id | safe }}");
        assert_eq!(
            safe("{% if a %}{{ a }}{% else %}{{ b | lower }}{% endif %}"),
            "{% if a %}{{ a | safe }}{% else %}{{ b | lower | safe }}{% endif %}"
        );
        assert_eq!(safe("{{ x | safe }}"), "{{ x | safe }}");
        assert_eq!(safe("{{x}}-{{  y  }}"), "{{x | safe}}-{{  y | safe  }}");
    }

    #[test]
    fn a_name_read_at_the_top_level_is_renamed_and_one_beneath_another_or_bound_is_kept() {
        assert_eq!(reads("{{ ids.x }}"), "{{ this['ids'].x }}");
        assert_eq!(reads("{{ this.ids }}"), "{{ this.ids }}");
        assert_eq!(reads("{% for ids in l %}{{ ids }}{% endfor %}"), "{% for ids in l %}{{ ids }}{% endfor %}");
        assert_eq!(reads("{{ [ item.x for item in l ] }}"), "{{ [ item.x for item in l ] }}");
        assert_eq!(reads("{{ item | upper }}"), "{{ this['item'] | upper }}");
    }

    #[test]
    fn a_filter_is_renamed_after_a_pipe_and_opening_a_section_but_not_as_a_field() {
        assert_eq!(json_decode_renamed("{{ c | json_decode | length }}"), "{{ c | as_json | length }}");
        assert_eq!(
            json_decode_renamed("{% filter json_decode %}{{ c }}{% endfilter %}"),
            "{% filter as_json %}{{ c }}{% endfilter %}"
        );
        assert_eq!(json_decode_renamed("{{ json_decode }}"), "{{ json_decode }}");
    }

    #[test]
    fn a_renamed_filter_s_literal_argument_is_negated_as_a_literal() {
        assert_eq!(negated("{{ t | subtract(seconds=20) }}"), "{{ t | shift(seconds=-20) }}");
        assert_eq!(negated("{{ t | subtract(seconds=-3600) }}"), "{{ t | shift(seconds=3600) }}");
        assert_eq!(negated("{{ t | subtract(seconds='20') }}"), "{{ t | shift(seconds=-20) }}");
        assert_eq!(negated("{{ t | subtract(seconds=1.5) }}"), "{{ t | shift(seconds=-1.5) }}");
    }

    #[test]
    fn a_renamed_filter_s_argument_read_when_the_template_renders_is_negated_then() {
        assert_eq!(negated("{{ t | subtract(seconds=s) }}"), "{{ t | shift(seconds=-(s)) }}");
        assert_eq!(negated("{{ t | subtract(seconds=s | int) }}"), "{{ t | shift(seconds=-(s | int)) }}");
        assert_eq!(negated("{{ t | subtract(seconds='soon') }}"), "{{ t | shift(seconds=-('soon')) }}");
    }

    #[test]
    fn a_renamed_filter_given_no_such_argument_gains_it_and_keeps_its_others() {
        assert_eq!(negated("{{ t | subtract }}"), "{{ t | shift(seconds=0) }}");
        assert_eq!(negated("{{ t | subtract() }}"), "{{ t | shift(seconds=0) }}");
        assert_eq!(negated("{{ t | subtract(format='%H') }}"), "{{ t | shift(seconds=0, format='%H') }}");
        assert_eq!(
            negated("{{ t | subtract(seconds=20, format='%H') | upper }}"),
            "{{ t | shift(seconds=-20, format='%H') | upper }}"
        );
    }

    #[test]
    fn every_application_of_the_filter_is_renamed_and_a_field_of_its_name_is_kept() {
        assert_eq!(
            negated("{{ a | subtract(seconds=1) }}-{{ subtract }}-{% filter subtract(seconds=2) %}{{ b }}{% endfilter %}"),
            "{{ a | shift(seconds=-1) }}-{{ subtract }}-{% filter shift(seconds=-2) %}{{ b }}{% endfilter %}"
        );
    }

    #[test]
    fn a_read_of_the_column_through_the_record_is_renamed_and_any_other_read_is_kept() {
        assert_eq!(first_column_as_item("{{ this[0] }}"), "{{ item }}");
        assert_eq!(first_column_as_item("{{ this['0'] | upper }}"), "{{ item | upper }}");
        assert_eq!(first_column_as_item("{{ this[1] }}"), "{{ this[1] }}");
        assert_eq!(first_column_as_item("{{ this.x }}"), "{{ this.x }}");
    }
}
