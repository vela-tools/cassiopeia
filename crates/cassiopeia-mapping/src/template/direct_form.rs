use crate::{
    template::{
        CompiledTemplate,
        TemplatePart,
        TemplateSource,
        field_path::FieldPath,
        field_reference::FieldReference,
        filter::{direct_filter::DirectFilter, written_language::WrittenLanguage},
        identifier::is_identifier,
        language_argument::LanguageArgument,
        reference_filter::ReferenceFilter,
        resolver::RECORD_VARIABLE,
        template_namespaces::TemplateNamespaces,
        template_origin::TemplateOrigin,
        template_shape::{ShapePiece, TemplateShape},
    },
    template_location::TemplateLocation,
};
use lazy_regex::regex;

/// Head identifiers a bare reference may not start with, because Tera does not read them as a
/// record field.
///
/// Tera's lexer turns `true`, `True`, `false`, and `False` into booleans, its parser turns `none`,
/// `None`, and `null` into the empty value and `not` into negation, and its interpreter answers
/// `__tera_context` with a dump of the whole context. `this` is bound to the record itself by the
/// resolver, not to a field named `this`.
const ENGINE_HEADS: [&str; 10] = [
    "true",
    "True",
    "false",
    "False",
    "none",
    "None",
    "null",
    "not",
    "__tera_context",
    RECORD_VARIABLE,
];

/// Path segments after a dot that Tera's lexer reads as booleans rather than as an attribute name.
const BOOLEAN_SEGMENTS: [&str; 4] = ["true", "True", "false", "False"];

/// Compiles a template that resolves without the templating engine, or returns `None` when it needs
/// Tera.
///
/// A template resolves directly when its shape (see [`TemplateShape`]) is a literal, one plain
/// reference, or a composite of both; anything else, malformed templates included, is left to Tera,
/// which either evaluates it or reports why it cannot.
///
/// A plain reference keeps `source` and `location` as its origin, since a reading filter it applies
/// can fail for one record, and reads its path under `namespaces`.
pub(crate) fn compile(source: &TemplateSource, location: &TemplateLocation, namespaces: TemplateNamespaces) -> Option<CompiledTemplate> {
    // The compiled template outlives the mapping the source and its location are borrowed from.
    let origin = || TemplateOrigin::new(source.clone(), location.clone());
    Some(match TemplateShape::of(source, namespaces) {
        TemplateShape::Literal(literal) => CompiledTemplate::Static(literal.to_owned()),
        TemplateShape::Reference(reference) => CompiledTemplate::Simple {
            reference: reference.into_reference(),
            origin: origin(),
        },
        TemplateShape::Composite(pieces) => CompiledTemplate::Composite {
            parts: pieces.into_iter().map(part).collect(),
            origin: origin(),
        },
        TemplateShape::Engine => return None,
    })
}

/// The part of a composite one piece of its shape compiles to.
fn part(piece: ShapePiece<'_>) -> TemplatePart {
    match piece {
        ShapePiece::Literal(literal) => TemplatePart::Static(literal.to_owned()),
        ShapePiece::Reference(reference) => TemplatePart::Dynamic(reference.into_reference()),
    }
}

/// Reads the body of one `{{ }}` as a plain reference, with the text of its field path, or returns
/// `None` when it is any other expression.
///
/// A plain reference is a field path (see [`field_path`]) followed by any number of filters, each
/// written as `|` and the filter (see [`reference_filter`]), with the ASCII whitespace Tera skips
/// around them: `code | ascii_id`, `codes|tokens`, `name | language_map(language=lang)`. The
/// filters are read from the end of the body, and a `|` inside quotes is never taken for one, so
/// neither a quoted `this['a|b']` key nor a quoted language ends a filter. The path's text is written
/// without the whitespace around it.
pub(crate) fn field_reference(body: &str, namespaces: TemplateNamespaces) -> Option<(FieldReference, &str)> {
    let mut filters = Vec::new();
    let mut rest = body;
    while let Some(pipe) = last_unquoted_pipe(rest)
        && let Some(filter) = rest.get(pipe + 1..).and_then(|written| reference_filter(written, namespaces))
    {
        filters.push(filter);
        rest = rest.get(..pipe)?;
    }
    filters.reverse();

    let path = field_path(rest, namespaces)?;
    Some((FieldReference::new(path, filters), trimmed(rest)))
}

/// The byte offset of the last `|` of `text` outside single or double quotes, if any.
fn last_unquoted_pipe(text: &str) -> Option<usize> {
    let mut quote = None;
    let mut last = None;
    for (offset, character) in text.char_indices() {
        if let Some(open) = quote {
            if character == open {
                quote = None;
            }
        } else if character == '\'' || character == '"' {
            quote = Some(character);
        } else if character == '|' {
            last = Some(offset);
        }
    }
    last
}

/// Reads the text after one `|` of a plain reference as a filter Cassiopeia applies itself, or
/// returns `None` when it is any other filter or call.
///
/// The filter is a [`DirectFilter`] written by its name alone, or `language_map`, by its name alone
/// or called with one `language` argument: a language in single or double quotes, holding no `\`
/// and no quote of its kind, which Tera would unescape or end there, or a field path. A blank
/// language names none, as no argument does.
fn reference_filter(written: &str, namespaces: TemplateNamespaces) -> Option<ReferenceFilter> {
    let written = trimmed(written);
    if let Ok(filter) = written.parse::<DirectFilter>() {
        return Some(ReferenceFilter::Direct(filter));
    }
    let call = regex!(r"^language_map(?:[\t\n\x0C\r ]*\([\t\n\x0C\r ]*language[\t\n\x0C\r ]*=(.*)\))?$"s).captures(written)?;
    let Some(argument) = call.get(1) else {
        return Some(ReferenceFilter::LanguageMap(None));
    };
    let argument = trimmed(argument.as_str());
    if let Some(captures) = regex!(r#"^(?:'([^'\\]*)'|"([^"\\]*)")$"#).captures(argument) {
        let quoted = captures.get(1).or_else(|| captures.get(2))?.as_str();
        return Some(ReferenceFilter::LanguageMap(
            WrittenLanguage::named(quoted).map(|language| LanguageArgument::Written(language.into_owned())),
        ));
    }
    field_path(argument, namespaces).map(|path| ReferenceFilter::LanguageMap(Some(LanguageArgument::Field(path))))
}

/// `text` without the ASCII whitespace Tera skips around a token.
fn trimmed(text: &str) -> &str {
    text.trim_matches(|character: char| character.is_ascii_whitespace())
}

/// Reads a field path, or returns `None` when the text is any other expression.
///
/// The grammar is the subset of Tera's expression syntax whose meaning a [`FieldPath`] reproduces
/// exactly, surrounded by the ASCII whitespace Tera skips inside delimiters:
///
/// - a dotted path of identifiers (see [`identifier`](crate::template::identifier)), `name`,
///   `properties.name`, or `ulica.številka`, whose head is not one of [`ENGINE_HEADS`] and whose
///   later segments are not one of [`BOOLEAN_SEGMENTS`]. A path with a non-ASCII segment is read
///   here because Tera cannot read it at all: its lexer accepts only ASCII identifiers;
/// - `this['key']`, a single-quoted key with no `.` (a path would split it into segments where Tera
///   reads one key) and no `\` (Tera unescapes it);
/// - `this[n]`, a decimal column index that Tera's lexer accepts as an integer, named by its value.
///
/// A `-` whitespace-control marker, an operator, a filter, a call, or a literal makes the text
/// something else, as does whitespace between the tokens of a path.
fn field_path(body: &str, namespaces: TemplateNamespaces) -> Option<FieldPath> {
    let reference = body.trim_matches(|character: char| character.is_ascii_whitespace());

    if let Some(captures) = regex!(r"^this\[(?:'([^'.\\]*)'|([0-9]+))\]$").captures(reference) {
        if let Some(key) = captures.get(1) {
            return Some(FieldPath::in_record(key.as_str(), namespaces));
        }
        // Tera reads the digits as an `i64`, so `this[007]` indexes column 7 and an index past the
        // `i64` range does not parse at all.
        let index: i64 = captures.get(2)?.as_str().parse().ok()?;
        return Some(FieldPath::in_record(index.to_string(), namespaces));
    }

    let mut segments = reference.split('.');
    let head = segments.next()?;
    let is_path =
        is_identifier(head) && !ENGINE_HEADS.contains(&head) && segments.all(|segment| is_identifier(segment) && !BOOLEAN_SEGMENTS.contains(&segment));

    is_path.then(|| FieldPath::new(reference, namespaces))
}

#[cfg(test)]
mod tests {
    use crate::{
        template::{
            CompiledTemplate,
            TemplatePart,
            TemplateSource,
            direct_form::{self, field_reference},
            filter::direct_filter::DirectFilter,
            input_reading::InputReading,
            template_input::TemplateInput,
            template_namespaces::TemplateNamespaces,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    /// The direct form `source` compiles to, declared as an entity name, or `None` when it needs
    /// Tera.
    fn compile(source: &str) -> Option<CompiledTemplate> {
        direct_form::compile(
            &TemplateSource::new(source),
            &TemplateLocation::new(Arc::from(Path::new("sensor.json5")), TemplateSite::EntityName),
            TemplateNamespaces::V4,
        )
    }

    /// The plain reference a body holds, as text, or `None` when it is not a plain reference.
    fn reference(body: &str) -> Option<String> {
        field_reference(body, TemplateNamespaces::V4).map(|(reference, _)| reference.to_string())
    }

    #[test]
    fn a_template_without_delimiters_is_a_literal() {
        assert!(matches!(compile("Start }} %} #}"), Some(CompiledTemplate::Static(literal)) if literal == "Start }} %} #}"));
        assert!(matches!(compile(""), Some(CompiledTemplate::Static(literal)) if literal.is_empty()));
    }

    #[test]
    fn a_lone_reference_is_a_direct_lookup() {
        assert!(matches!(compile("{{ id }}"), Some(CompiledTemplate::Simple { reference: key, .. }) if key.path().as_str() == "id"));
    }

    #[test]
    fn literal_text_around_references_is_a_concatenation() {
        let Some(CompiledTemplate::Composite { parts, .. }) = compile("a{{ x }}b{{ y }}") else {
            panic!("expected a concatenation");
        };

        assert!(matches!(
            parts.as_slice(),
            [TemplatePart::Static(a), TemplatePart::Dynamic(x), TemplatePart::Static(b), TemplatePart::Dynamic(y)]
                if a == "a" && x.path().as_str() == "x" && b == "b" && y.path().as_str() == "y"
        ));
    }

    #[test]
    fn two_adjacent_references_are_a_concatenation() {
        assert!(matches!(compile("{{ a }}{{ b }}"), Some(CompiledTemplate::Composite { parts, .. }) if parts.len() == 2));
    }

    #[test]
    fn a_tag_or_a_comment_anywhere_needs_the_engine() {
        assert!(compile("{% if a %}{{ a }}{% endif %}").is_none());
        assert!(compile("{%if a%}x{%endif%}").is_none());
        assert!(compile("{{ a }} {# note #}").is_none());
        assert!(compile("text {% raw %}").is_none());
    }

    #[test]
    fn an_unclosed_reference_needs_the_engine() {
        assert!(compile("Station-{{ id").is_none());
        assert!(compile("{{ a }} {{ b").is_none());
    }

    #[test]
    fn a_body_that_is_not_a_reference_needs_the_engine() {
        assert!(compile("Station-{{ id | upper }}").is_none());
        assert!(compile("{{ a + 1 }}").is_none());
    }

    #[test]
    fn a_dotted_path_of_identifiers_is_a_reference() {
        assert_eq!(reference("a").as_deref(), Some("a"));
        assert_eq!(reference(" properties.name ").as_deref(), Some("properties.name"));
        assert_eq!(reference("_x9.y_.Z").as_deref(), Some("_x9.y_.Z"));
        assert_eq!(reference("vars.valid_from").as_deref(), Some("vars.valid_from"));
    }

    #[test]
    fn surrounding_ascii_whitespace_is_ignored() {
        assert_eq!(reference("\t\n\x0C\r id \n").as_deref(), Some("id"));
    }

    #[test]
    fn whitespace_tera_does_not_skip_is_not_ignored() {
        assert_eq!(reference("\u{a0}id"), None);
        assert_eq!(reference("id\u{0B}"), None);
    }

    #[test]
    fn a_quoted_key_on_this_is_a_reference_to_that_key() {
        assert_eq!(reference("this['CO(GT)']").as_deref(), Some("CO(GT)"));
        assert_eq!(reference("this['City Name']").as_deref(), Some("City Name"));
        assert_eq!(reference("this['']").as_deref(), Some(""));
    }

    #[test]
    fn a_quoted_key_a_path_would_misread_is_not_a_reference() {
        assert_eq!(reference("this['a.b']"), None);
        assert_eq!(reference(r"this['a\'b']"), None);
        assert_eq!(reference(r#"this["a"]"#), None);
    }

    #[test]
    fn a_vars_key_on_this_reads_the_record_while_a_bare_vars_path_reads_the_run_variables() {
        assert_eq!(
            field_reference("this['vars']", TemplateNamespaces::V4).unwrap().0.path().record_key(),
            Some("vars")
        );
        assert_eq!(field_reference("vars.network", TemplateNamespaces::V4).unwrap().0.path().record_key(), None);
    }

    #[test]
    fn a_positional_index_on_this_names_its_column_by_value() {
        assert_eq!(reference("this[0]").as_deref(), Some("0"));
        assert_eq!(reference("this[12]").as_deref(), Some("12"));
        assert_eq!(reference("this[007]").as_deref(), Some("7"));
    }

    #[test]
    fn a_positional_index_tera_cannot_lex_is_not_a_reference() {
        assert_eq!(reference("this[99999999999999999999]"), None);
    }

    #[test]
    fn names_tera_reads_as_something_other_than_a_field_are_not_references() {
        for body in [
            "true",
            "True",
            "false",
            "False",
            "none",
            "None",
            "null",
            "not",
            "__tera_context",
            "this",
            "this.a",
        ] {
            assert_eq!(reference(body), None, "{body}");
        }
    }

    #[test]
    fn a_boolean_after_a_dot_is_not_a_reference() {
        assert_eq!(reference("a.true"), None);
        assert_eq!(reference("a.False"), None);
    }

    #[test]
    fn reserved_words_tera_reads_as_variables_are_references() {
        for body in ["and", "or", "in", "is", "loop", "self", "a.not", "a.none", "context"] {
            assert_eq!(reference(body).as_deref(), Some(body), "{body}");
        }
    }

    #[test]
    fn any_other_expression_is_not_a_reference() {
        for body in [
            "-a",
            "a -",
            "a.0",
            "a . b",
            "a..b",
            ".a",
            "a.",
            "1a",
            "a b",
            "a | upper",
            "a(b)",
            "a[0]",
            "a['b']",
            "this [0]",
            "this[ 0 ]",
            "this[-1]",
            "'lit'",
            "42",
            "a ~ b",
            "station-id",
            "",
        ] {
            assert_eq!(reference(body), None, "{body}");
        }
    }

    #[test]
    fn a_lone_non_ascii_reference_is_a_direct_lookup() {
        assert!(matches!(compile("{{ čas }}"), Some(CompiledTemplate::Simple { reference: key, .. }) if key.path().as_str() == "čas"));
    }

    #[test]
    fn literal_text_around_a_non_ascii_reference_is_a_concatenation() {
        let Some(CompiledTemplate::Composite { parts, .. }) = compile("Ura-{{ čas }}") else {
            panic!("expected a concatenation");
        };

        assert!(matches!(
            parts.as_slice(),
            [TemplatePart::Static(prefix), TemplatePart::Dynamic(key)] if prefix == "Ura-" && key.path().as_str() == "čas"
        ));
    }

    #[test]
    fn a_dotted_non_ascii_path_is_a_direct_lookup_of_both_segments() {
        let Some(CompiledTemplate::Simple { reference: path, .. }) = compile("{{ ulica.številka }}") else {
            panic!("expected a direct lookup");
        };

        assert_eq!(path.path().as_str(), "ulica.številka");
        let variables = InputReading::none();
        let record = serde_json::json!({"ulica": {"številka": 12}});
        assert_eq!(
            path.read(TemplateInput::new(&record, &variables), &mut OmittedNulls::default()),
            Ok(serde_json::json!(12))
        );
    }

    #[test]
    fn unicode_identifiers_are_references() {
        for body in ["Città", "naïve", "_x", "číslo_2", "a.naïve.ž"] {
            assert_eq!(reference(body).as_deref(), Some(body), "{body}");
        }
    }

    #[test]
    fn non_ascii_text_that_is_not_an_identifier_is_not_a_reference() {
        for body in ["č as", "č-a", "a²", "čas.", ".čas", "čas.true", "\u{a0}čas"] {
            assert_eq!(reference(body), None, "{body}");
        }
        assert!(compile("{{ č as }}").is_none());
        assert!(compile("{{ č-a }}").is_none());
    }

    #[test]
    fn a_reference_followed_by_a_direct_filter_is_a_direct_lookup() {
        let Some(CompiledTemplate::Simple { reference, .. }) = compile("{{ code | ascii_id }}") else {
            panic!("expected a direct lookup");
        };

        assert_eq!(reference.path().as_str(), "code");
        assert_eq!(reference.to_string(), "code | ascii_id");
    }

    #[test]
    fn literal_text_around_a_filtered_reference_is_a_concatenation() {
        let Some(CompiledTemplate::Composite { parts, .. }) = compile("urn:ngsi-ld:Dataset:{{ name | ascii_id }}") else {
            panic!("expected a concatenation");
        };

        assert!(matches!(
            parts.as_slice(),
            [TemplatePart::Static(prefix), TemplatePart::Dynamic(reference)]
                if prefix == "urn:ngsi-ld:Dataset:" && reference.to_string() == "name | ascii_id"
        ));
    }

    #[test]
    fn direct_filters_are_read_however_they_are_spaced_and_chained() {
        assert_eq!(reference("codes|tokens").as_deref(), Some("codes | tokens"));
        assert_eq!(reference(" codes \t|\n tokens | ascii_id ").as_deref(), Some("codes | tokens | ascii_id"));
        assert_eq!(reference("this[2] | tokens").as_deref(), Some("2 | tokens"));
        assert_eq!(reference("čas | ascii_id").as_deref(), Some("čas | ascii_id"));
    }

    #[test]
    fn a_bar_inside_a_quoted_key_is_part_of_the_key() {
        assert_eq!(
            field_reference("this['a|ascii_id']", TemplateNamespaces::V4).unwrap().0.path().as_str(),
            "a|ascii_id"
        );

        let filtered = field_reference("this['a|b'] | tokens", TemplateNamespaces::V4).unwrap().0;
        assert_eq!(filtered.path().as_str(), "a|b");
        assert_eq!(filtered, field_reference("this['a|b']|tokens", TemplateNamespaces::V4).unwrap().0);
    }

    #[test]
    fn a_filtered_reference_holds_its_filters_in_written_order() {
        let reference = field_reference("codes | tokens | ascii_id", TemplateNamespaces::V4).unwrap().0;

        assert_eq!(reference.to_string(), "codes | tokens | ascii_id");
        assert_ne!(reference, field_reference("codes | ascii_id | tokens", TemplateNamespaces::V4).unwrap().0);
        assert_eq!(
            field_reference("code | ascii_id", TemplateNamespaces::V4).unwrap().0.to_string(),
            format!("code | {}", DirectFilter::AsciiId)
        );
    }

    #[test]
    fn any_other_filter_or_a_direct_filter_with_arguments_needs_the_engine() {
        for template in [
            "{{ code | ascii_id | upper }}",
            "{{ code | upper | ascii_id }}",
            "{{ code | ascii_id() }}",
            "{{ code | tokens(sep=',') }}",
            "{{ | ascii_id }}",
            "{{ code || ascii_id }}",
            "{{ code | \u{a0}ascii_id }}",
            "{{ code | asciiId }}",
            "Station-{{ code | ascii_id | lower }}",
        ] {
            assert!(compile(template).is_none(), "{template}");
        }
    }

    #[test]
    fn a_reference_followed_only_by_reading_filters_is_a_direct_lookup() {
        for (template, reference) in [
            ("{{ t | as_number }}", "t | as_number"),
            ("{{ payload|as_json }}", "payload | as_json"),
            ("{{ stops | tokens | as_integer }}", "stops | tokens | as_integer"),
            ("{{ this['open?'] | as_boolean }}", "open? | as_boolean"),
        ] {
            assert!(
                matches!(compile(template), Some(CompiledTemplate::Simple { reference: found, .. }) if found.to_string() == reference),
                "{template}"
            );
        }
    }

    #[test]
    fn literal_text_around_a_reading_filter_is_a_concatenation() {
        let Some(CompiledTemplate::Composite { parts, .. }) = compile("{{ t | as_number }} °C") else {
            panic!("expected a concatenation");
        };

        assert!(matches!(
            parts.as_slice(),
            [TemplatePart::Dynamic(reference), TemplatePart::Static(unit)] if reference.to_string() == "t | as_number" && unit == " °C"
        ));
    }

    #[test]
    fn a_reading_filter_inside_a_larger_expression_needs_the_engine() {
        for template in [
            "{{ (t + 1) | as_number }}",
            "{{ t | as_number | round }}",
            "{{ s | split(pat=',') | as_integer }}",
            "{{ t | as_number() }}",
            "{% if open | as_boolean %}open{% endif %}",
        ] {
            assert!(compile(template).is_none(), "{template}");
        }
    }

    #[test]
    fn language_map_with_or_without_its_language_is_a_direct_lookup() {
        for (template, reference) in [
            ("{{ name | language_map }}", "name | language_map"),
            ("{{ name|language_map(language='en') }}", "name | language_map(language='en')"),
            (r#"{{ name | language_map(language="sl") }}"#, "name | language_map(language='sl')"),
            ("{{ name | language_map ( language = 'en' ) }}", "name | language_map(language='en')"),
            ("{{ name | language_map(language=lang) }}", "name | language_map(language=lang)"),
            (
                "{{ name | language_map(language=system.language) }}",
                "name | language_map(language=system.language)",
            ),
            ("{{ name | language_map(language=this['lang tag']) }}", "name | language_map(language=lang tag)"),
            ("{{ this['a|b'] | language_map(language='x|y') }}", "a|b | language_map(language='x|y')"),
            ("{{ name | language_map(language='') }}", "name | language_map"),
        ] {
            assert!(
                matches!(compile(template), Some(CompiledTemplate::Simple { reference: found, .. }) if found.to_string() == reference),
                "{template}: {:?}",
                compile(template)
            );
        }
    }

    #[test]
    fn language_map_with_any_other_argument_or_followed_by_another_filter_needs_the_engine() {
        for template in [
            "{{ name | language_map() }}",
            "{{ name | language_map(lang='en') }}",
            "{{ name | language_map(language='en', other=1) }}",
            "{{ name | language_map(language=true) }}",
            "{{ name | language_map(language=lang | lower) }}",
            r"{{ name | language_map(language='e\'n') }}",
            "{{ name | language_map(language=) }}",
            "{{ name | language_map | length }}",
            "{{ name | language_map(language='en') | upper }}",
        ] {
            assert!(compile(template).is_none(), "{template}");
        }
    }

    #[test]
    fn a_bar_inside_a_quoted_language_is_part_of_the_language() {
        let reference = field_reference("name | language_map(language='a|tokens')", TemplateNamespaces::V4).unwrap().0;

        assert_eq!(reference.to_string(), "name | language_map(language='a|tokens')");
    }

    #[test]
    fn a_direct_lookup_keeps_where_it_was_written() {
        let Some(CompiledTemplate::Simple { origin, .. }) = compile("{{ t | as_integer }}") else {
            panic!("expected a direct lookup");
        };

        assert_eq!(origin.source, TemplateSource::new("{{ t | as_integer }}"));
        assert_eq!(origin.location.site, TemplateSite::EntityName);
    }
}
