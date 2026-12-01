use crate::template::{
    filter_application::applied_filters,
    lexer::{Lexeme, LexemeKind},
};
use std::ops::Range;

/// What the value of one keyword argument of a filter call writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArgumentValue<'s> {
    /// A string literal, its quotes included.
    Text(&'s str),
    /// A number literal, after a `-` when `negative`.
    Number {
        /// Whether a `-` precedes the digits.
        negative: bool,
        /// The digits, a decimal point included.
        digits: &'s str,
    },
    /// Anything else, such as a field of the record, whose value is known only when the template
    /// renders.
    Expression,
}

impl ArgumentValue<'_> {
    /// The value `lexemes` write: a literal when they are one string or one number, which a `-` may
    /// precede, and an expression otherwise.
    fn of<'s>(lexemes: &[Lexeme<'s>]) -> ArgumentValue<'s> {
        match lexemes {
            [text] if text.kind == LexemeKind::StringLiteral => ArgumentValue::Text(text.text),
            [number] if number.kind == LexemeKind::Number => ArgumentValue::Number {
                negative: false,
                digits: number.text,
            },
            [minus, number] if minus.is_symbol("-") && number.kind == LexemeKind::Number => ArgumentValue::Number {
                negative: true,
                digits: number.text,
            },
            _other => ArgumentValue::Expression,
        }
    }

    /// The literal as the template writes it, quotes and sign included, or `None` for an
    /// expression.
    pub(crate) fn literal(self) -> Option<String> {
        match self {
            ArgumentValue::Text(text) => Some(text.to_owned()),
            ArgumentValue::Number { negative: true, digits } => Some(format!("-{digits}")),
            ArgumentValue::Number { negative: false, digits } => Some(digits.to_owned()),
            ArgumentValue::Expression => None,
        }
    }
}

/// The text a string literal holds, without its quotes.
pub(crate) fn unquoted(quoted: &str) -> &str {
    quoted.get(1..quoted.len().saturating_sub(1)).unwrap_or_default()
}

/// One keyword argument of a filter call, `name=value`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeywordArgument<'s> {
    /// The argument's name.
    pub(crate) name: &'s str,
    /// What its value writes.
    pub(crate) value: ArgumentValue<'s>,
    /// The byte offsets of its value in the template.
    pub(crate) span: Range<usize>,
}

/// One application of a filter, with the keyword arguments it is called with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FilterCall<'s> {
    /// The filter's name, as the template writes it.
    pub(crate) name: Lexeme<'s>,
    /// The `(` opening the arguments, when the call has parentheses.
    pub(crate) open: Option<Lexeme<'s>>,
    /// The keyword arguments, in the order the call writes them.
    pub(crate) arguments: Vec<KeywordArgument<'s>>,
}

impl<'s> FilterCall<'s> {
    /// The argument the call gives under `name`, if it gives one.
    pub(crate) fn argument(&self, name: &str) -> Option<&KeywordArgument<'s>> {
        self.arguments.iter().find(|argument| argument.name == name)
    }
}

/// Every application of the filter `filter` in `lexemes`, in the order the template writes them.
pub(crate) fn filter_calls<'s>(lexemes: &[Lexeme<'s>], filter: &str) -> Vec<FilterCall<'s>> {
    applied_filters(lexemes)
        .filter(|&index| lexemes[index].text == filter)
        .map(|index| {
            let rest = lexemes.get(index + 1..).unwrap_or_default();
            let open = rest.first().filter(|open| open.is_symbol("(")).copied();
            FilterCall {
                name: lexemes[index],
                open,
                arguments: open.map_or_else(Vec::new, |_| keyword_arguments(rest.get(1..).unwrap_or_default())),
            }
        })
        .collect()
}

/// The keyword arguments `body`, the lexemes after a call's `(`, writes before the `)` closing it.
fn keyword_arguments<'s>(body: &[Lexeme<'s>]) -> Vec<KeywordArgument<'s>> {
    let mut arguments = Vec::new();
    let mut depth = 0_usize;
    let mut start = 0;
    for (index, lexeme) in body.iter().enumerate() {
        match (lexeme.kind, lexeme.text) {
            (LexemeKind::Close, _) => break,
            (LexemeKind::Symbol, "(" | "[" | "{") => depth += 1,
            (LexemeKind::Symbol, ")" | "]" | "}") if depth > 0 => depth -= 1,
            (LexemeKind::Symbol, ")") => {
                arguments.extend(keyword_argument(&body[start..index]));
                break;
            }
            (LexemeKind::Symbol, ",") if depth == 0 => {
                arguments.extend(keyword_argument(&body[start..index]));
                start = index + 1;
            }
            (LexemeKind::Open(_) | LexemeKind::Identifier | LexemeKind::Number | LexemeKind::StringLiteral | LexemeKind::Symbol, _) => {}
        }
    }
    arguments
}

/// The keyword argument `lexemes` write, `name=value`, or `None` for anything else.
fn keyword_argument<'s>(lexemes: &[Lexeme<'s>]) -> Option<KeywordArgument<'s>> {
    match lexemes {
        [name, equals, value @ .., last] if name.kind == LexemeKind::Identifier && equals.is_symbol("=") => {
            let first = value.first().unwrap_or(last);
            Some(KeywordArgument {
                name: name.text,
                value: ArgumentValue::of(lexemes.get(2..).unwrap_or_default()),
                span: first.offset..last.end(),
            })
        }
        _other => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::template::{
        filter_call::{ArgumentValue, filter_calls},
        lexer::{Lexeme, Lexer},
    };
    use pretty_assertions::assert_eq;

    /// Each argument of each call of `filter` in `source`, as its name, its value, and the text its
    /// span covers.
    fn arguments<'s>(source: &'s str, filter: &str) -> Vec<Vec<(&'s str, ArgumentValue<'s>, &'s str)>> {
        let lexemes = Lexer::new(source).map_while(Result::ok).collect::<Vec<Lexeme<'_>>>();
        filter_calls(&lexemes, filter)
            .into_iter()
            .map(|call| {
                call.arguments
                    .into_iter()
                    .map(|argument| (argument.name, argument.value, &source[argument.span]))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn each_keyword_argument_is_read_with_the_span_of_its_value() {
        assert_eq!(
            arguments("{{ t | shift(by='PT1H', seconds=-20, at=x | int) }}", "shift"),
            [vec![
                ("by", ArgumentValue::Text("'PT1H'"), "'PT1H'"),
                ("seconds", ArgumentValue::Number { negative: true, digits: "20" }, "-20"),
                ("at", ArgumentValue::Expression, "x | int"),
            ]]
        );
    }

    #[test]
    fn a_nested_call_or_list_stays_inside_its_argument() {
        assert_eq!(
            arguments("{{ t | shift(at=f(a=1, b=[2, 3]), n=4) }}", "shift"),
            [vec![
                ("at", ArgumentValue::Expression, "f(a=1, b=[2, 3])"),
                ("n", ArgumentValue::Number { negative: false, digits: "4" }, "4"),
            ]]
        );
    }

    #[test]
    fn a_call_without_parentheses_has_no_arguments_and_another_filter_is_not_read() {
        let lexemes = Lexer::new("{{ t | shift | upper }}").map_while(Result::ok).collect::<Vec<Lexeme<'_>>>();
        let calls = filter_calls(&lexemes, "shift");

        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].open, None);
        assert_eq!(calls[0].arguments, Vec::new());
        assert_eq!(filter_calls(&lexemes, "lower"), Vec::new());
    }
}
