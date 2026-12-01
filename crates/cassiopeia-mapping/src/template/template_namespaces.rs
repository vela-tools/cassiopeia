use crate::template::{
    filter_application::applied_filters,
    lexer::{Lexeme, Lexer},
    v4_filter::V4Filter,
};

/// The names a template reads besides the fields of the record, fixed when the template is
/// compiled.
///
/// A bare name reads a field of the record, `{{ name }}` meaning `{{ this.name }}`, except for the
/// names of the template's namespaces. Each template is compiled under one set, so what a name reads
/// never changes once the template is loaded: a source field called `ids` keeps being that field in
/// every template that does not read the `ids` namespace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TemplateNamespaces {
    /// The namespaces of a mapping format v4 template: `this` and `vars` beside the record's fields,
    /// `{{ context }}` read whole as the record where an attribute source is that reference alone,
    /// and the `json_decode` filter.
    ///
    /// Exists for mapping format v4 only, and is removed with it.
    V4,
    /// The namespaces of a template that reads the identifiers a record gives its entities: `this`,
    /// `vars`, `ids`, which holds the identifier of each entity the record produces keyed by its
    /// label, and `item`, the item an entity, or a list element, is produced for.
    Entities,
}

impl TemplateNamespaces {
    /// Whether templates under this set read the `ids` and `item` namespaces.
    #[must_use]
    pub const fn reads_entities(self) -> bool {
        match self {
            TemplateNamespaces::V4 => false,
            TemplateNamespaces::Entities => true,
        }
    }

    /// The first filter `template` calls that templates under this set may not call, if any: a
    /// [`V4Filter`] outside a mapping format v4 template.
    ///
    /// The filter is registered with the one engine every template shares, so the namespaces a
    /// template is compiled under refuse it rather than the engine.
    #[must_use]
    pub fn refused_filter(self, template: &str) -> Option<V4Filter> {
        match self {
            TemplateNamespaces::V4 => None,
            TemplateNamespaces::Entities => {
                let lexemes = Lexer::new(template).map_while(Result::ok).collect::<Vec<Lexeme<'_>>>();
                applied_filters(&lexemes).find_map(|index| V4Filter::named(lexemes[index].text))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::template::{template_namespaces::TemplateNamespaces, v4_filter::V4Filter};
    use pretty_assertions::assert_eq;

    #[test]
    fn json_decode_is_refused_outside_a_v4_template() {
        assert_eq!(TemplateNamespaces::Entities.refused_filter("{{ x | json_decode }}"), Some(V4Filter::JsonDecode));
        assert_eq!(TemplateNamespaces::V4.refused_filter("{{ x | json_decode }}"), None);
    }

    #[test]
    fn date_subtract_seconds_is_refused_outside_a_v4_template() {
        assert_eq!(
            TemplateNamespaces::Entities.refused_filter("{{ t | date_subtract_seconds(seconds=20) }}"),
            Some(V4Filter::DateSubtractSeconds)
        );
        assert_eq!(TemplateNamespaces::V4.refused_filter("{{ t | date_subtract_seconds(seconds=20) }}"), None);
    }

    #[test]
    fn json_decode_opening_a_filter_block_is_refused_outside_a_v4_template() {
        assert_eq!(
            TemplateNamespaces::Entities.refused_filter("{% filter json_decode %}{{ x }}{% endfilter %}"),
            Some(V4Filter::JsonDecode)
        );
        assert_eq!(TemplateNamespaces::V4.refused_filter("{% filter json_decode %}{{ x }}{% endfilter %}"), None);
    }

    #[test]
    fn a_field_called_json_decode_is_not_the_filter() {
        assert_eq!(TemplateNamespaces::Entities.refused_filter("{{ json_decode }}"), None);
    }
}
