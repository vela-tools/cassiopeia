use cassiopeia_mapping::template::{
    TemplateSource,
    filter::{
        date_shift::{DATE_SHIFT, SECONDS},
        date_subtract_seconds::DATE_SUBTRACT_SECONDS,
        direct_filter::DirectFilter,
        json_decode::JSON_DECODE,
    },
    resolver::RECORD_VARIABLE,
    source_rewrite::{renamed_filter, renamed_filter_negating, renamed_reads, renamed_record_column},
    template_namespaces::TemplateNamespaces,
    template_shape::TemplateShape,
    top_level_names::top_level_names,
};

/// The names a mapping format v5 template reads as something other than a field of the record:
/// `ids` and `item`, its namespaces, and `let` and `request`, which v5 reserves.
const SHADOWED: [&str; 4] = ["ids", "item", "let", "request"];

/// The name each item of an `each` list is bound as.
const ITEM: &str = "item";

/// The name the run variables are bound as, in v4 and v5 alike.
const VARIABLES: &str = "vars";

/// Why a template that shifted a time with `date_subtract_seconds` changes.
pub(crate) const DATE_SHIFT_CAUSE: &str = "a template of this entity shifts a time with `date_subtract_seconds`, written as `date_shift` with `seconds` negated; `date_shift` refuses a time without an offset, such as `2026-04-03T22:00:20`, which `date_subtract_seconds` read as UTC, so append a `Z` to such a time, reads a whole-number epoch by its magnitude, where `date_subtract_seconds` read every integer as seconds, and reads `seconds` only as a number";

/// The record a v4 entity template's templates read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TemplateScope {
    /// The source record, as every entity template but one kind of synthetic entity reads it.
    Record,
    /// One token of a `ListRelationship`'s source in place of the record, as `{"0": token}`, which
    /// the synthetic entity the relationship declares reads as `{{ this[0] }}`.
    Token,
}

/// Converts the templates of one v4 entity template to the namespaces of mapping format v5, noting
/// whether a template reading a token reads anything else of the record.
#[derive(Debug)]
pub(crate) struct TemplateMigration {
    /// What the templates read.
    scope: TemplateScope,
    /// Whether a template of a token's entity reads the record beyond the token.
    reads_record: bool,
    /// Whether a template shifts a time with `date_subtract_seconds`.
    shifts_dates: bool,
}

impl TemplateMigration {
    /// Converts templates reading `scope`.
    pub(crate) const fn new(scope: TemplateScope) -> TemplateMigration {
        TemplateMigration {
            scope,
            reads_record: false,
            shifts_dates: false,
        }
    }

    /// Whether a template of a token's entity read the record beyond the token, which v4 read as
    /// nothing.
    pub(crate) const fn reads_record(&self) -> bool {
        self.reads_record
    }

    /// Whether a template shifts a time with `date_subtract_seconds`, which v5 writes as
    /// `date_shift` reading its input differently.
    pub(crate) const fn shifts_dates(&self) -> bool {
        self.shifts_dates
    }

    /// `source`, a template of a v4 document, as a v5 template that reads what it read: a field
    /// named after a v5 namespace or a reserved name read through `this`, as `{{ this['ids'] }}`, the
    /// `json_decode` filter as `as_json`, `date_subtract_seconds(seconds=N)` as
    /// `date_shift(seconds=-N)`, and, for a token's entity, the token as `{{ item }}`.
    pub(crate) fn template(&mut self, source: &TemplateSource) -> TemplateSource {
        let renamed = renamed_reads(source, |name| SHADOWED.contains(&name).then(|| format!("{RECORD_VARIABLE}['{name}']")));
        let decoded = renamed_filter(&renamed, JSON_DECODE, DirectFilter::AsJson);
        // `date_subtract_seconds` read a missing `seconds` as 0.
        let converted = renamed_filter_negating(&decoded, DATE_SUBTRACT_SECONDS, DATE_SHIFT, SECONDS, 0);
        if converted != decoded {
            self.shifts_dates = true;
        }
        match self.scope {
            TemplateScope::Record => converted,
            TemplateScope::Token => {
                let token = renamed_record_column(&converted, 0, ITEM);
                if top_level_names(token.as_str()).iter().any(|name| *name != ITEM && *name != VARIABLES) {
                    self.reads_record = true;
                }
                token
            }
        }
    }

    /// `source`, the template of a value member, converted as [`template`](Self::template) converts
    /// it, except a lone `{{ context }}`, which a v4 value reads as the whole record, and v5 as
    /// `{{ this }}`.
    pub(crate) fn value(&mut self, source: &TemplateSource) -> TemplateSource {
        match TemplateShape::of(source, TemplateNamespaces::V4) {
            TemplateShape::Reference(reference) if reference.reference().is_whole_record() => {
                if self.scope == TemplateScope::Token {
                    self.reads_record = true;
                }
                TemplateSource::new(format!("{{{{ {RECORD_VARIABLE} }}}}"))
            }
            TemplateShape::Literal(_) | TemplateShape::Reference(_) | TemplateShape::Composite(_) | TemplateShape::Engine => self.template(source),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::migration::template_migration::{TemplateMigration, TemplateScope};
    use cassiopeia_mapping::template::TemplateSource;
    use pretty_assertions::assert_eq;

    fn converted(scope: TemplateScope, text: &str) -> (String, bool) {
        let mut migration = TemplateMigration::new(scope);
        let template = migration.value(&TemplateSource::new(text));
        (template.as_str().to_owned(), migration.reads_record())
    }

    #[test]
    fn a_lone_context_becomes_this_and_a_field_named_after_a_namespace_is_read_through_this() {
        assert_eq!(converted(TemplateScope::Record, "{{ context }}").0, "{{ this }}");
        assert_eq!(converted(TemplateScope::Record, "{{ ids }}").0, "{{ this['ids'] }}");
        assert_eq!(
            converted(TemplateScope::Record, "{{ let }}-{{ request }}").0,
            "{{ this['let'] }}-{{ this['request'] }}"
        );
        assert_eq!(converted(TemplateScope::Record, "{{ context.x }}").0, "{{ context.x }}");
    }

    #[test]
    fn json_decode_becomes_as_json() {
        assert_eq!(
            converted(TemplateScope::Record, "{{ cast | json_decode | length }}").0,
            "{{ cast | as_json | length }}"
        );
    }

    #[test]
    fn date_subtract_seconds_becomes_date_shift_with_its_seconds_negated_and_is_noted() {
        let mut migration = TemplateMigration::new(TemplateScope::Record);
        assert_eq!(
            migration
                .template(&TemplateSource::new("{{ end | date_subtract_seconds(seconds=20, format='%H:%M') }}"))
                .as_str(),
            "{{ end | date_shift(seconds=-20, format='%H:%M') }}"
        );
        assert!(migration.shifts_dates());

        let mut untouched = TemplateMigration::new(TemplateScope::Record);
        untouched.template(&TemplateSource::new("{{ end | date_shift(seconds=-20) }}"));
        assert!(!untouched.shifts_dates());
    }

    #[test]
    fn a_token_is_read_as_the_item_and_any_other_read_of_the_record_is_noted() {
        assert_eq!(
            converted(TemplateScope::Token, "{{ this[0] | upper }}"),
            ("{{ item | upper }}".to_owned(), false)
        );
        assert_eq!(converted(TemplateScope::Token, "{{ name }}"), ("{{ name }}".to_owned(), true));
        assert_eq!(
            converted(TemplateScope::Token, "{{ vars.network }}-{{ this['0'] }}"),
            ("{{ vars.network }}-{{ item }}".to_owned(), false)
        );
    }
}
