use crate::template::{
    TemplateSource,
    filter::direct_filter::DirectFilter,
    lexer::{Lexeme, LexemeKind, Lexer, Opener},
    template_namespaces::TemplateNamespaces,
    uri::{
        filter_section::FilterSection,
        insertion::Insertion,
        uri_part::UriPart,
        uri_template::{UriForm, UriTemplate},
        uri_template_error::UriTemplateError,
    },
};
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
use cassiopeia_uri_template::uri_text::UriText;
use vec1::{Vec1, vec1};

/// The statement that opens a filter section.
const FILTER: &str = "filter";

/// The statement that closes a filter section.
const END_FILTER: &str = "endfilter";

/// The engine's filter that inserts a value as it is.
const SAFE: &str = "safe";

/// One piece of a URI template's text, as classification splits it.
enum Segment<'a> {
    /// Literal text.
    Literal(&'a str),
    /// One expression, written as a template of its own, and how its value is inserted.
    Expression { template: String, insertion: Insertion },
    /// A filter section whose every expression is inserted raw, its body written without the
    /// `| safe` of each.
    Section { filter: DirectFilter, body: String },
}

impl UriTemplate {
    /// Classifies the text of a URI template, reading `namespaces`, into the form it takes.
    ///
    /// Text with no template syntax is a literal URI; one expression with nothing around it is the
    /// whole URI; literal text around expressions and around `{% filter %}` sections whose every
    /// expression ends in `| safe` is a composite. Anything else (another statement, a comment, a
    /// whitespace-control marker, or a section with an expression that is encoded) is rendered whole
    /// by the engine, as is text the engine will report as malformed when it is compiled.
    ///
    /// # Errors
    /// Returns [`UriTemplateError::LiteralNotUri`] for a literal that is no URI,
    /// [`UriTemplateError::LiteralText`] for the literal text of a composite that is no URI text, and
    /// [`UriTemplateError::SectionGivesNoText`] for a section whose filter never gives text.
    pub fn classify(source: &TemplateSource, namespaces: TemplateNamespaces) -> Result<UriTemplate, UriTemplateError> {
        Ok(UriTemplate::new(UriForm::classify(source)?, namespaces))
    }
}

impl UriForm {
    /// Classifies the text of a URI template into the form it takes (see
    /// [`UriTemplate::classify`]).
    ///
    /// # Errors
    /// Returns the errors of [`UriTemplate::classify`].
    pub fn classify(source: &TemplateSource) -> Result<UriForm, UriTemplateError> {
        let text = source.as_str();
        let Some(segments) = segments(text) else {
            // The classified template is held apart from the document it was read from.
            return Ok(UriForm::Rendered(source.clone()));
        };

        match segments.as_slice() {
            [] | [Segment::Literal(_)] => NgsiLdUri::parse(text.to_owned())
                .map(UriForm::Literal)
                .map_err(|source| UriTemplateError::LiteralNotUri {
                    template: Box::from(text),
                    source,
                }),
            // The classified template is held apart from the document it was read from.
            [Segment::Expression { .. }] => Ok(UriForm::Whole(source.clone())),
            [_, ..] => {
                let parts = segments.into_iter().map(|segment| part(text, segment)).collect::<Result<Vec<UriPart>, _>>()?;
                // A template that is no composite is rendered whole, so the form owns its own source.
                Ok(Vec1::try_from_vec(parts).map_or_else(|_| UriForm::Rendered(source.clone()), UriForm::Composite))
            }
        }
    }
}

/// The part of a composite a segment of `template` is.
///
/// # Errors
/// Returns [`UriTemplateError::LiteralText`] for literal text that is no URI text, and
/// [`UriTemplateError::SectionGivesNoText`] for a section whose filter never gives text.
fn part(template: &str, segment: Segment<'_>) -> Result<UriPart, UriTemplateError> {
    match segment {
        Segment::Literal(literal) => UriText::new(literal).map(UriPart::Literal).map_err(|source| UriTemplateError::LiteralText {
            template: Box::from(template),
            source,
        }),
        Segment::Expression { template, insertion } => Ok(UriPart::Expression {
            template: TemplateSource::new(template),
            insertion,
        }),
        Segment::Section { filter, .. } if !filter.gives_uri_text() => Err(UriTemplateError::SectionGivesNoText {
            template: Box::from(template),
            filter,
        }),
        Segment::Section { filter, body } => Ok(UriPart::Section(FilterSection::new(filter, vec1![TemplateSource::new(body)]))),
    }
}

/// Splits `text` into the segments of a literal or composite URI template, or `None` when it has to
/// be rendered whole by the engine.
fn segments(text: &str) -> Option<Vec<Segment<'_>>> {
    let lexemes = Lexer::new(text).collect::<Result<Vec<Lexeme<'_>>, _>>().ok()?;
    let mut segments = Vec::new();
    let mut text_start = 0;
    let mut index = 0;
    while let Some(open) = lexemes.get(index) {
        let (inner, close, after) = body(&lexemes, index)?;
        push_literal(&mut segments, &text[text_start..open.offset])?;
        match open.kind {
            LexemeKind::Open(Opener::Expression) => {
                segments.push(expression(text, open, inner, close));
                text_start = close.end();
                index = after;
            }
            LexemeKind::Open(Opener::Statement) => {
                let (section, end, next) = section(text, &lexemes, inner, close, after)?;
                segments.push(section);
                text_start = end;
                index = next;
            }
            LexemeKind::Open(Opener::Comment | Opener::Raw)
            | LexemeKind::Close
            | LexemeKind::Identifier
            | LexemeKind::Number
            | LexemeKind::StringLiteral
            | LexemeKind::Symbol => return None,
        }
    }
    push_literal(&mut segments, &text[text_start..])?;
    Some(segments)
}

/// The lexemes inside the body `lexemes[open]` opens, its closing lexeme, and the index just past
/// it, or `None` when the body uses whitespace control, which trims literal text, or is not closed.
fn body<'l, 'a>(lexemes: &'l [Lexeme<'a>], open: usize) -> Option<(&'l [Lexeme<'a>], &'l Lexeme<'a>, usize)> {
    let opener = lexemes.get(open)?;
    if !matches!(opener.kind, LexemeKind::Open(_)) || opener.text.ends_with('-') {
        return None;
    }
    let close = open + 1 + lexemes.get(open + 1..)?.iter().position(|lexeme| lexeme.kind == LexemeKind::Close)?;
    let closer = lexemes.get(close)?;
    if closer.text.starts_with('-') {
        return None;
    }
    Some((lexemes.get(open + 1..close)?, closer, close + 1))
}

/// Records literal text, or `None` when it holds a comment or a raw block the lexer skipped, which
/// only the engine renders as written.
fn push_literal<'a>(segments: &mut Vec<Segment<'a>>, literal: &'a str) -> Option<()> {
    if literal.contains("{#") || literal.contains("{%") || literal.contains("{{") {
        return None;
    }
    if !literal.is_empty() {
        segments.push(Segment::Literal(literal));
    }
    Some(())
}

/// The `| safe` that ends an expression's body, as its pipe and its name, if it ends in one.
fn trailing_safe<'l, 'a>(inner: &'l [Lexeme<'a>]) -> Option<(&'l Lexeme<'a>, &'l Lexeme<'a>)> {
    match inner {
        [.., pipe, name] if pipe.is_symbol("|") && name.kind == LexemeKind::Identifier && name.text == SAFE => Some((pipe, name)),
        [..] => None,
    }
}

/// The expression `{{ … }}` opened by `open` and closed by `close`, as a template of its own without
/// a trailing `| safe`, inserted raw when it has one and encoded otherwise.
fn expression<'a>(text: &str, open: &Lexeme<'_>, inner: &[Lexeme<'_>], close: &Lexeme<'_>) -> Segment<'a> {
    match trailing_safe(inner) {
        Some((pipe, safe)) => Segment::Expression {
            template: format!("{}{}", text[open.offset..pipe.offset].trim_end(), &text[safe.end()..close.end()]),
            insertion: Insertion::Raw,
        },
        None => Segment::Expression {
            template: text[open.offset..close.end()].to_owned(),
            insertion: Insertion::Encoded,
        },
    }
}

/// The filter section the statement `inner` opens, the offset just past its `{% endfilter %}`, and
/// the index of the lexeme after it, or `None` when the statement is not `filter <name>` of a
/// filter Cassiopeia applies itself, the section nests another, or one of its expressions is not
/// inserted raw.
fn section<'a>(text: &str, lexemes: &[Lexeme<'a>], inner: &[Lexeme<'a>], close: &Lexeme<'a>, after: usize) -> Option<(Segment<'a>, usize, usize)> {
    let [keyword, name] = inner else {
        return None;
    };
    if keyword.kind != LexemeKind::Identifier || keyword.text != FILTER || name.kind != LexemeKind::Identifier {
        return None;
    }
    let filter = name.text.parse::<DirectFilter>().ok()?;

    let mut stripped = String::new();
    let mut copy_from = close.end();
    let mut index = after;
    loop {
        let open = lexemes.get(index)?;
        let (inner, close, next) = body(lexemes, index)?;
        match open.kind {
            LexemeKind::Open(Opener::Statement) => match inner {
                [end] if end.kind == LexemeKind::Identifier && end.text == END_FILTER => {
                    stripped.push_str(&text[copy_from..open.offset]);
                    return Some((Segment::Section { filter, body: stripped }, close.end(), next));
                }
                [first, ..] if first.kind == LexemeKind::Identifier && first.text == FILTER => return None,
                [..] => {}
            },
            LexemeKind::Open(Opener::Expression) => {
                let (pipe, safe) = trailing_safe(inner)?;
                stripped.push_str(text[copy_from..pipe.offset].trim_end());
                copy_from = safe.end();
            }
            LexemeKind::Open(Opener::Comment | Opener::Raw)
            | LexemeKind::Close
            | LexemeKind::Identifier
            | LexemeKind::Number
            | LexemeKind::StringLiteral
            | LexemeKind::Symbol => return None,
        }
        index = next;
    }
}

#[cfg(test)]
mod tests {
    use crate::template::{
        TemplateSource,
        filter::direct_filter::DirectFilter,
        template_namespaces::TemplateNamespaces,
        uri::{
            filter_section::FilterSection,
            insertion::Insertion,
            uri_part::UriPart,
            uri_template::{UriForm, UriTemplate},
            uri_template_error::UriTemplateError,
        },
    };
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
    use cassiopeia_uri_template::{literal_error::LiteralError, uri_text::UriText};
    use pretty_assertions::assert_eq;
    use vec1::vec1;

    fn classify(template: &str) -> Result<UriForm, UriTemplateError> {
        UriForm::classify(&TemplateSource::new(template))
    }

    #[test]
    fn text_without_template_syntax_is_a_literal_uri() {
        assert_eq!(
            classify("urn:ngsi-ld:Device:gateway"),
            Ok(UriForm::Literal(NgsiLdUri::parse("urn:ngsi-ld:Device:gateway".to_owned()).unwrap()))
        );
    }

    #[test]
    fn one_expression_alone_is_the_whole_uri() {
        assert_eq!(classify("{{ uri }}"), Ok(UriForm::Whole(TemplateSource::new("{{ uri }}"))));
    }

    #[test]
    fn literal_text_around_expressions_is_a_composite() {
        assert_eq!(
            classify("urn:ngsi-ld:T:{{ x }}-{{ y | safe }}"),
            Ok(UriForm::Composite(vec1![
                UriPart::Literal(UriText::new("urn:ngsi-ld:T:").unwrap()),
                UriPart::Expression {
                    template: TemplateSource::new("{{ x }}"),
                    insertion: Insertion::Encoded,
                },
                UriPart::Literal(UriText::new("-").unwrap()),
                UriPart::Expression {
                    template: TemplateSource::new("{{ y }}"),
                    insertion: Insertion::Raw,
                },
            ]))
        );
    }

    #[test]
    fn a_filter_section_of_raw_expressions_is_a_section_without_its_safes() {
        assert_eq!(
            classify("urn:ngsi-ld:T:{% filter ascii_id %}Station-{{ x | safe }}{% endfilter %}"),
            Ok(UriForm::Composite(vec1![
                UriPart::Literal(UriText::new("urn:ngsi-ld:T:").unwrap()),
                UriPart::Section(FilterSection::new(DirectFilter::AsciiId, vec1![TemplateSource::new("Station-{{ x }}")])),
            ]))
        );
    }

    #[test]
    fn a_section_whose_filter_never_gives_text_is_refused_and_one_that_reads_a_number_is_kept() {
        for filter in ["tokens", "as_array", "as_object", "as_geometry", "as_boolean"] {
            let template = format!("urn:ngsi-ld:T:{{% filter {filter} %}}{{{{ x | safe }}}}{{% endfilter %}}");

            assert_eq!(
                classify(&template),
                Err(UriTemplateError::SectionGivesNoText {
                    template: Box::from(template.as_str()),
                    filter: filter.parse().unwrap(),
                }),
                "{filter}"
            );
        }
        assert!(matches!(
            classify("urn:ngsi-ld:T:{% filter as_integer %}{{ x | safe }}{% endfilter %}"),
            Ok(UriForm::Composite(_))
        ));
    }

    #[test]
    fn a_tag_or_a_section_with_an_encoded_expression_is_rendered_whole() {
        for template in [
            "{% if true %}urn:ngsi-ld:T:{{ x }}{% endif %}",
            "urn:ngsi-ld:T:{% filter ascii_id %}{{ x }}{% endfilter %}",
            "urn:ngsi-ld:T:{{- x }}",
            "urn:ngsi-ld:T:{# note #}{{ x }}",
        ] {
            assert_eq!(classify(template), Ok(UriForm::Rendered(TemplateSource::new(template))), "{template}");
        }
    }

    #[test]
    fn literal_text_that_is_no_uri_text_is_refused() {
        assert_eq!(
            classify("urn:ngsi-ld:T:a b{{ x }}"),
            Err(UriTemplateError::LiteralText {
                template: Box::from("urn:ngsi-ld:T:a b{{ x }}"),
                source: LiteralError::NotUriCharacter { character: ' ', offset: 15 },
            })
        );
    }

    #[test]
    fn a_literal_that_is_no_uri_is_refused() {
        assert!(matches!(classify("B 12"), Err(UriTemplateError::LiteralNotUri { .. })));
    }

    #[test]
    fn a_classified_template_reads_the_namespaces_it_is_classified_under() {
        let template = UriTemplate::classify(&TemplateSource::new("{{ ids.owner }}"), TemplateNamespaces::Entities).unwrap();

        assert_eq!(template.namespaces(), TemplateNamespaces::Entities);
        assert_eq!(template.form(), &UriForm::Whole(TemplateSource::new("{{ ids.owner }}")));
    }
}
