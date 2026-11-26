use crate::template::{
    field_path::IDS,
    lexer::{Lexeme, LexemeKind, Lexer},
    top_level_names::{bound_names, reads_name},
};

/// One read of the `ids` namespace in a template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdsRead<'s> {
    /// The identifiers of the entity template of this label, as `{{ ids.owner }}` or
    /// `{{ ids['owner'] }}` read them.
    Label(&'s str),
    /// The namespace whole, as `{{ ids }}` reads it, or by a key computed when the template renders,
    /// as `{{ ids[name] }}` reads it, so any label can be read.
    Whole,
}

/// Every read of the `ids` namespace in `source`, in the order they appear.
///
/// A read of `ids` beneath another name, such as `{{ this.ids }}`, and one of a variable the
/// template binds itself, such as the loop variable of `{% for ids in rows %}`, reads no namespace
/// (see [`top_level_names`](crate::template::top_level_names::top_level_names)). A template that
/// does not lex reads what its lexed part reads, since compiling it reports the rest.
#[must_use]
pub fn ids_reads(source: &str) -> Vec<IdsRead<'_>> {
    let lexemes = Lexer::new(source).map_while(Result::ok).collect::<Vec<Lexeme<'_>>>();
    let bound = bound_names(&lexemes);
    let mut reads = Vec::new();
    let mut in_body = false;
    for (index, lexeme) in lexemes.iter().enumerate() {
        match lexeme.kind {
            LexemeKind::Open(_) => in_body = true,
            LexemeKind::Close => in_body = false,
            LexemeKind::Identifier if in_body && lexeme.text == IDS && reads_name(&lexemes, index) && !bound.contains(&lexeme.text) => {
                reads.push(read_after(&lexemes[index..]));
            }
            LexemeKind::Identifier | LexemeKind::Number | LexemeKind::StringLiteral | LexemeKind::Symbol => {}
        }
    }
    reads
}

/// What the read of `ids` that `lexemes` start at reads: the label a `.` or a quoted key in brackets
/// names right after it, or the namespace whole.
fn read_after<'s>(lexemes: &[Lexeme<'s>]) -> IdsRead<'s> {
    match lexemes {
        [ids, dot, label, ..] if dot.is_symbol(".") && ids.touches(dot) && dot.touches(label) && label.kind == LexemeKind::Identifier => {
            IdsRead::Label(label.text)
        }
        [_, open, key, close, ..] if open.is_symbol("[") && key.kind == LexemeKind::StringLiteral && close.is_symbol("]") => {
            key.text.get(1..key.text.len().saturating_sub(1)).map_or(IdsRead::Whole, IdsRead::Label)
        }
        _other => IdsRead::Whole,
    }
}

#[cfg(test)]
mod tests {
    use crate::template::ids_reads::{IdsRead, ids_reads};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_label_read_with_a_dot_or_a_quoted_key_is_read_by_its_label() {
        assert_eq!(ids_reads("{{ ids.owner }}"), [IdsRead::Label("owner")]);
        assert_eq!(
            ids_reads("{{ ids['owner'] }}-{{ ids[\"models\"] | first }}"),
            [IdsRead::Label("owner"), IdsRead::Label("models")]
        );
        assert_eq!(
            ids_reads("{% if ids.owner %}{{ ids.owner }}{% endif %}"),
            [IdsRead::Label("owner"), IdsRead::Label("owner")]
        );
    }

    #[test]
    fn the_namespace_read_whole_or_by_a_computed_key_can_read_any_label() {
        assert_eq!(ids_reads("{{ ids }}"), [IdsRead::Whole]);
        assert_eq!(ids_reads("{{ ids[kind] }}"), [IdsRead::Whole]);
        assert_eq!(ids_reads("{{ ids | length }}"), [IdsRead::Whole]);
    }

    #[test]
    fn a_field_named_ids_a_bound_variable_and_literal_text_read_no_namespace() {
        assert_eq!(ids_reads("{{ this.ids }}"), []);
        assert_eq!(ids_reads("{{ this['ids'] }}"), []);
        assert_eq!(ids_reads("{% for ids in rows %}{{ ids.owner }}{% endfor %}"), []);
        assert_eq!(ids_reads("urn:ngsi-ld:ids.owner"), []);
        assert_eq!(ids_reads("{{ code }}"), []);
    }
}
