use crate::template::{
    field_path::{IDS, ITEM},
    lexer::{Lexeme, LexemeKind, Lexer},
    top_level_names::{bound_names, reads_name},
};

/// A namespace a record binds a mapping format v5 template to read beside the record and the run
/// variables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundNamespace {
    /// The identifiers of the record's entities, read as `{{ ids.<label> }}`.
    Ids,
    /// The item the entity is produced for, read as `{{ item }}`.
    Item,
}

impl BoundNamespace {
    /// The name a template reads the namespace through.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            BoundNamespace::Ids => IDS,
            BoundNamespace::Item => ITEM,
        }
    }
}

/// One read of a namespace in a template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamespaceRead<'s> {
    /// The member of this name, as `{{ ids.owner }}` or `{{ ids['owner'] }}` read the identifiers
    /// of the entity template labelled `owner`, and `{{ item.code }}` the `code` of the item.
    Member(&'s str),
    /// The namespace whole, as `{{ ids }}` reads it, or by a key computed when the template renders,
    /// as `{{ ids[name] }}` reads it, so any member can be read.
    Whole,
}

/// Every read of `namespace` in `source`, in the order they appear.
///
/// A read of the namespace's name beneath another name, such as `{{ this.ids }}`, and one of a
/// variable the template binds itself, such as the loop variable of `{% for ids in rows %}`, reads
/// no namespace (see [`top_level_names`](crate::template::top_level_names::top_level_names)). A
/// template that does not lex reads what its lexed part reads, since compiling it reports the rest.
#[must_use]
pub fn namespace_reads(source: &str, namespace: BoundNamespace) -> Vec<NamespaceRead<'_>> {
    let lexemes = Lexer::new(source).map_while(Result::ok).collect::<Vec<Lexeme<'_>>>();
    let bound = bound_names(&lexemes);
    let mut reads = Vec::new();
    let mut in_body = false;
    for (index, lexeme) in lexemes.iter().enumerate() {
        match lexeme.kind {
            LexemeKind::Open(_) => in_body = true,
            LexemeKind::Close => in_body = false,
            LexemeKind::Identifier if in_body && lexeme.text == namespace.name() && reads_name(&lexemes, index) && !bound.contains(&lexeme.text) => {
                reads.push(read_after(&lexemes[index..]));
            }
            LexemeKind::Identifier | LexemeKind::Number | LexemeKind::StringLiteral | LexemeKind::Symbol => {}
        }
    }
    reads
}

/// What the read of a namespace that `lexemes` start at reads: the member a `.` or a quoted key in
/// brackets names right after it, or the namespace whole.
fn read_after<'s>(lexemes: &[Lexeme<'s>]) -> NamespaceRead<'s> {
    match lexemes {
        [name, dot, member, ..] if dot.is_symbol(".") && name.touches(dot) && dot.touches(member) && member.kind == LexemeKind::Identifier => {
            NamespaceRead::Member(member.text)
        }
        [_, open, key, close, ..] if open.is_symbol("[") && key.kind == LexemeKind::StringLiteral && close.is_symbol("]") => key
            .text
            .get(1..key.text.len().saturating_sub(1))
            .map_or(NamespaceRead::Whole, NamespaceRead::Member),
        _other => NamespaceRead::Whole,
    }
}

#[cfg(test)]
mod tests {
    use crate::template::namespace_reads::{
        BoundNamespace::{Ids, Item},
        NamespaceRead,
        namespace_reads,
    };
    use pretty_assertions::assert_eq;

    #[test]
    fn a_member_read_with_a_dot_or_a_quoted_key_is_read_by_its_name() {
        assert_eq!(namespace_reads("{{ ids.owner }}", Ids), [NamespaceRead::Member("owner")]);
        assert_eq!(
            namespace_reads("{{ ids['owner'] }}-{{ ids[\"models\"] | first }}", Ids),
            [NamespaceRead::Member("owner"), NamespaceRead::Member("models")]
        );
        assert_eq!(
            namespace_reads("{% if ids.owner %}{{ ids.owner }}{% endif %}", Ids),
            [NamespaceRead::Member("owner"), NamespaceRead::Member("owner")]
        );
        assert_eq!(
            namespace_reads("{{ item.name | upper }}-{{ item['station id'].code }}", Item),
            [NamespaceRead::Member("name"), NamespaceRead::Member("station id")]
        );
    }

    #[test]
    fn the_namespace_read_whole_or_by_a_computed_key_can_read_any_member() {
        assert_eq!(namespace_reads("{{ ids }}", Ids), [NamespaceRead::Whole]);
        assert_eq!(namespace_reads("{{ ids[kind] }}", Ids), [NamespaceRead::Whole]);
        assert_eq!(namespace_reads("{{ ids | length }}", Ids), [NamespaceRead::Whole]);
        assert_eq!(
            namespace_reads("{% for key, value in item %}{{ value }}{% endfor %}", Item),
            [NamespaceRead::Whole]
        );
    }

    #[test]
    fn a_field_of_the_namespace_s_name_a_bound_variable_and_literal_text_read_no_namespace() {
        assert_eq!(namespace_reads("{{ this.ids }}", Ids), []);
        assert_eq!(namespace_reads("{{ this['ids'] }}", Ids), []);
        assert_eq!(namespace_reads("{% for ids in rows %}{{ ids.owner }}{% endfor %}", Ids), []);
        assert_eq!(namespace_reads("{% for item in rows %}{{ item.code }}{% endfor %}", Item), []);
        assert_eq!(namespace_reads("{{ [ ids.x for ids in rows ] }}", Ids), []);
        assert_eq!(namespace_reads("{{ [ item.x for item in rows ] }}", Item), []);
        assert_eq!(namespace_reads("urn:ngsi-ld:ids.owner", Ids), []);
        assert_eq!(namespace_reads("{{ code }}", Ids), []);
    }

    #[test]
    fn only_the_namespace_asked_for_is_read() {
        assert_eq!(namespace_reads("{{ ids.owner }}-{{ item.code }}", Item), [NamespaceRead::Member("code")]);
        assert_eq!(namespace_reads("{{ ids.owner }}-{{ item.code }}", Ids), [NamespaceRead::Member("owner")]);
    }

    #[test]
    fn each_namespace_is_read_through_its_own_name() {
        assert_eq!((Ids.name(), Item.name()), ("ids", "item"));
    }
}
