use crate::template::lexer::{Lexeme, LexemeKind, Lexer, Opener};

/// The words of Tera's own syntax, which read no name: statement tags, operators, the test keyword,
/// and the literals, `none` and its spellings among them.
const KEYWORDS: [&str; 33] = [
    "if",
    "elif",
    "else",
    "endif",
    "for",
    "in",
    "endfor",
    "set",
    "set_global",
    "filter",
    "endfilter",
    "macro",
    "endmacro",
    "block",
    "endblock",
    "raw",
    "endraw",
    "include",
    "import",
    "extends",
    "break",
    "continue",
    "is",
    "and",
    "or",
    "not",
    "true",
    "false",
    "True",
    "False",
    "none",
    "None",
    "null",
];

/// The names `source` reads at its top level, each once, in the order they first appear: the first
/// segment of every reference, such as `ids` in `{{ ids.owner }}` and `item` in
/// `{{ item | upper }}`.
///
/// A name read beneath another, such as `ids` in `{{ this.ids }}`, a key in brackets, such as
/// `{{ this['ids'] }}`, a filter or test, a function called, a keyword argument, and a word of Tera's
/// own syntax, such as `if` or `in`, read none. Only
/// expressions and statements are read, never literal text or comments, and a template that does
/// not lex reads what its lexed part reads, since compiling it reports the rest.
#[must_use]
pub fn top_level_names(source: &str) -> Vec<&str> {
    let lexemes = Lexer::new(source).map_while(Result::ok).collect::<Vec<Lexeme<'_>>>();
    let bound = bound_names(&lexemes);
    let mut names: Vec<&str> = Vec::new();
    let mut in_body = false;
    for (index, lexeme) in lexemes.iter().enumerate() {
        match lexeme.kind {
            LexemeKind::Open(_) => in_body = true,
            LexemeKind::Close => in_body = false,
            LexemeKind::Identifier if in_body && reads_name(&lexemes, index) && !bound.contains(&lexeme.text) => {
                if !names.contains(&lexeme.text) {
                    names.push(lexeme.text);
                }
            }
            LexemeKind::Identifier | LexemeKind::Number | LexemeKind::StringLiteral | LexemeKind::Symbol => {}
        }
    }
    names
}

/// The names the template binds itself: the loop variables a `{% for %}` statement or a list
/// comprehension, such as `h` in `{{ [h.x for h in rows] }}`, names, and the variable a `{% set %}`
/// or `{% set_global %}` statement assigns. A template reading one of them reads its own variable,
/// wherever it reads it, not a name of the record or of a namespace.
pub(crate) fn bound_names<'s>(lexemes: &[Lexeme<'s>]) -> Vec<&'s str> {
    let mut bound = Vec::new();
    for (index, lexeme) in lexemes.iter().enumerate() {
        if lexeme.kind != LexemeKind::Identifier {
            continue;
        }
        let opens_statement = index
            .checked_sub(1)
            .and_then(|previous| lexemes.get(previous))
            .is_some_and(|previous| previous.kind == LexemeKind::Open(Opener::Statement));
        let rest = lexemes.get(index + 1..).unwrap_or_default();
        match lexeme.text {
            // A list comprehension's `for` stands inside an expression, not at the start of a
            // statement, so every `for` binds, unless it is a member, as in `this.for`.
            "for" if !is_beneath(lexemes, index) => bound.extend(
                rest.iter()
                    .take_while(|binding| binding.kind != LexemeKind::Close && !(binding.kind == LexemeKind::Identifier && binding.text == "in"))
                    .filter(|binding| binding.kind == LexemeKind::Identifier)
                    .map(|binding| binding.text),
            ),
            "set" | "set_global" if opens_statement => bound.extend(
                rest.first()
                    .filter(|binding| binding.kind == LexemeKind::Identifier)
                    .map(|binding| binding.text),
            ),
            _other => {}
        }
    }
    bound
}

/// Whether the identifier at `index` is a segment beneath the name before it, as `x` in `this.x` is.
fn is_beneath(lexemes: &[Lexeme<'_>], index: usize) -> bool {
    index
        .checked_sub(1)
        .and_then(|previous| lexemes.get(previous))
        .is_some_and(|previous| previous.is_symbol(".") && previous.touches(&lexemes[index]))
}

/// Whether the identifier at `index` is a name read at the top level rather than a segment beneath
/// another name, a filter, a test, a function called, or a keyword argument.
pub(crate) fn reads_name(lexemes: &[Lexeme<'_>], index: usize) -> bool {
    let previous = index.checked_sub(1).and_then(|previous| lexemes.get(previous));
    let next = lexemes.get(index + 1);
    let after_next = lexemes.get(index + 2);
    let beneath = is_beneath(lexemes, index);
    let is_word = |lexeme: &Lexeme<'_>, word: &str| lexeme.kind == LexemeKind::Identifier && lexeme.text == word;
    // A negated test names its test after `is not`.
    let negated_test = index
        .checked_sub(2)
        .and_then(|before| lexemes.get(before..index))
        .is_some_and(|pair| matches!(pair, [is, not] if is_word(is, "is") && is_word(not, "not")));
    let filter_or_test = negated_test || previous.is_some_and(|previous| previous.is_symbol("|") || is_word(previous, "is"));
    let called = next.is_some_and(|next| next.is_symbol("("));
    let keyword = next.is_some_and(|next| next.is_symbol("=")) && !after_next.is_some_and(|after| after.is_symbol("="));
    !(KEYWORDS.contains(&lexemes[index].text) || beneath || filter_or_test || called || keyword)
}

#[cfg(test)]
mod tests {
    use crate::template::top_level_names::top_level_names;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_loop_variable_and_a_set_variable_are_the_template_s_own_wherever_they_are_read() {
        assert_eq!(top_level_names("{% for item in this.rows %}{{ item }}{% endfor %}"), ["this"]);
        assert_eq!(top_level_names("{% for key, ids in pairs %}{{ key }}{{ ids }}{% endfor %}"), ["pairs"]);
        assert_eq!(top_level_names("{% set ids = code | upper %}{{ ids }}"), ["code"]);
        assert_eq!(top_level_names("{% set_global let = 1 %}{{ let }}{{ request }}"), ["request"]);
    }

    #[test]
    fn the_variables_a_list_comprehension_binds_are_the_template_s_own_and_its_list_and_condition_are_read() {
        assert_eq!(top_level_names("{{ [ h.x for h in rows ] }}"), ["rows"]);
        assert_eq!(top_level_names("{{ [ item.x for item in rows if item.x > least ] }}"), ["rows", "least"]);
        assert_eq!(top_level_names("{{ [ ids for key, ids in pairs ] }}"), ["pairs"]);
        assert_eq!(top_level_names("{% set codes = [ c | upper for c in parts ] %}{{ codes }}"), ["parts"]);
    }

    #[test]
    fn a_member_named_for_binds_nothing() {
        assert_eq!(top_level_names("{{ this.for ~ item }}"), ["this", "item"]);
    }

    #[test]
    fn the_first_segment_of_every_reference_is_read() {
        assert_eq!(top_level_names("{{ ids.owner }}"), ["ids"]);
        assert_eq!(top_level_names("urn:x:{{ item | upper }}-{{ code }}"), ["item", "code"]);
        assert_eq!(top_level_names("{% if let %}{{ request.path }}{% endif %}"), ["let", "request"]);
    }

    #[test]
    fn a_key_beneath_another_a_bracketed_key_a_filter_a_function_and_a_keyword_argument_read_no_name() {
        assert_eq!(top_level_names("{{ this.ids }}"), ["this"]);
        assert_eq!(top_level_names("{{ this['ids'] }}"), ["this"]);
        assert_eq!(top_level_names("{{ x | tokens }}"), ["x"]);
        assert_eq!(top_level_names("{{ x | split(pat=' ') }}"), ["x"]);
        assert_eq!(top_level_names("{{ now() }}"), Vec::<&str>::new());
        assert_eq!(top_level_names("{{ x is defined }}"), ["x"]);
        assert_eq!(top_level_names("{{ x is not defined }}"), ["x"]);
        assert_eq!(top_level_names("{{ x not in y }}"), ["x", "y"]);
        assert_eq!(top_level_names("{{ a == b }}"), ["a", "b"]);
    }

    #[test]
    fn the_none_literal_in_any_spelling_reads_no_name() {
        assert_eq!(
            top_level_names("{% if x is not none and y != None and z != null %}{{ x }}{% endif %}"),
            ["x", "y", "z"]
        );
    }

    #[test]
    fn literal_text_reads_no_name() {
        assert_eq!(top_level_names("urn:ngsi-ld:ids:item"), Vec::<&str>::new());
    }
}
