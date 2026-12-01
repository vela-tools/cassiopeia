use crate::template::lexer::{Lexeme, LexemeKind};

/// The statement that applies a filter to a section of a template.
const FILTER: &str = "filter";

/// The positions in `lexemes` of every filter name the template applies: the name after a `|`, as
/// `upper` in `{{ code | upper }}`, and the name after `filter` opening a section, as `upper` in
/// `{% filter upper %}`.
///
/// A name in any other position, such as a field called `upper`, applies no filter.
pub(crate) fn applied_filters<'l>(lexemes: &'l [Lexeme<'_>]) -> impl Iterator<Item = usize> + 'l {
    lexemes.windows(2).enumerate().filter_map(|(index, pair)| {
        let applies = pair[0].is_symbol("|") || (pair[0].kind == LexemeKind::Identifier && pair[0].text == FILTER);
        (applies && pair[1].kind == LexemeKind::Identifier).then_some(index + 1)
    })
}

#[cfg(test)]
mod tests {
    use crate::template::{
        filter_application::applied_filters,
        lexer::{Lexeme, Lexer},
    };
    use pretty_assertions::assert_eq;

    /// The names `source` applies as filters, in order.
    fn applied(source: &str) -> Vec<&str> {
        let lexemes = Lexer::new(source).map_while(Result::ok).collect::<Vec<Lexeme<'_>>>();
        applied_filters(&lexemes).map(|index| lexemes[index].text).collect()
    }

    #[test]
    fn a_name_after_a_pipe_or_opening_a_filter_section_is_applied() {
        assert_eq!(applied("{{ code | trim | upper }}"), ["trim", "upper"]);
        assert_eq!(applied("{% filter upper %}{{ code }}{% endfilter %}"), ["upper"]);
    }

    #[test]
    fn a_field_named_after_a_filter_applies_nothing() {
        assert_eq!(applied("{{ upper ~ this.trim }}"), Vec::<&str>::new());
        assert_eq!(applied("{{ '| upper' }}"), Vec::<&str>::new());
    }
}
