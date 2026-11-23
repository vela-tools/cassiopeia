use crate::template::{field_path::FieldPath, filter::direct_filter::DirectFilter, resolver::is_absent, template_input::TemplateInput};
use serde_json::Value as JsonValue;
use std::{borrow::Cow, fmt};

/// A plain reference: a field path, followed by the filters Cassiopeia applies itself, such as `id`
/// or `code | ascii_id`.
///
/// It is what one `{{ }}` of a template Cassiopeia resolves without Tera holds, so reading it never
/// enters the engine.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FieldReference {
    /// The field the reference reads.
    path: FieldPath,
    /// The filters applied to the field's value, in the order they are written.
    filters: Vec<DirectFilter>,
}

impl FieldReference {
    /// A reference reading `path` and applying `filters` to its value in order.
    #[must_use]
    pub const fn new(path: FieldPath, filters: Vec<DirectFilter>) -> FieldReference {
        FieldReference { path, filters }
    }

    /// The field the reference reads.
    #[must_use]
    pub const fn path(&self) -> &FieldPath {
        &self.path
    }

    /// Whether this is the reference an attribute source writes, alone, to take the whole record as
    /// its value: `context` with no filter.
    #[must_use]
    pub fn is_whole_record(&self) -> bool {
        self.filters.is_empty() && self.path.is_whole_record()
    }

    /// Reads the value this reference gives out of a template input, or [`JsonValue::Null`] when
    /// [`value`](Self::value) gives none.
    #[must_use]
    pub fn read(&self, input: TemplateInput<'_>) -> JsonValue {
        self.value(input).map_or(JsonValue::Null, Cow::into_owned)
    }

    /// The value this reference gives in a template input: the field's value with every filter
    /// applied, or `None` when the input does not have the field.
    ///
    /// A filtered reference also gives `None` when the field holds null or empty text, so `{{ code |
    /// ascii_id }}` names no identifier over such a field, as `{{ code }}` names none. An unfiltered
    /// reference gives the value borrowed from the input, null and empty text included.
    #[must_use]
    pub fn value<'a>(&self, input: TemplateInput<'a>) -> Option<Cow<'a, JsonValue>> {
        let found = self.path.lookup(input)?;
        match self.filters.split_first() {
            None => Some(Cow::Borrowed(found)),
            Some(_) if is_absent(found) => None,
            Some((first, rest)) => Some(Cow::Owned(rest.iter().fold(first.apply(found), |value, filter| filter.apply(&value)))),
        }
    }
}

/// Displays the reference as a template writes it, `code | ascii_id`, with the path displayed as
/// [`FieldPath`] displays it. A derive cannot join a list of filters behind the path, so this is
/// written by hand.
impl fmt::Display for FieldReference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.path)?;
        self.filters.iter().try_for_each(|filter| write!(formatter, " | {filter}"))
    }
}

#[cfg(test)]
mod tests {
    use crate::template::{
        field_path::FieldPath,
        field_reference::FieldReference,
        filter::direct_filter::DirectFilter,
        run_variables::RunVariables,
        template_input::TemplateInput,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use std::borrow::Cow;

    /// A reference to `path` applying `filters`.
    fn reference(path: &str, filters: &[DirectFilter]) -> FieldReference {
        FieldReference::new(FieldPath::new(path), filters.to_vec())
    }

    /// What `reference` reads from `record`.
    fn read(reference: &FieldReference, record: &JsonValue) -> JsonValue {
        reference.read(TemplateInput::new(record, &RunVariables::none()))
    }

    #[test]
    fn an_unfiltered_reference_reads_the_field_as_it_is() {
        let plain = reference("code", &[]);

        assert_eq!(read(&plain, &json!({"code": "E 7/W"})), json!("E 7/W"));
        assert_eq!(read(&plain, &json!({"code": ""})), json!(""));
        assert_eq!(read(&plain, &json!({})), JsonValue::Null);
    }

    #[test]
    fn an_unfiltered_reference_borrows_the_value_from_the_input() {
        let record = json!({"code": "E7W"});
        let variables = RunVariables::none();
        let value = reference("code", &[]).value(TemplateInput::new(&record, &variables));

        assert!(matches!(value, Some(Cow::Borrowed(found)) if found == "E7W"));
    }

    #[test]
    fn a_filtered_reference_applies_its_filter() {
        assert_eq!(
            read(&reference("name", &[DirectFilter::AsciiId]), &json!({"name": "München Hbf"})),
            json!("MunchenHbf")
        );
        assert_eq!(
            read(&reference("codes", &[DirectFilter::Tokens]), &json!({"codes": "744 777, 320"})),
            json!(["744", "777", "320"])
        );
    }

    #[test]
    fn filters_apply_in_the_order_they_are_written() {
        let record = json!({"codes": "a-1 b-2"});

        assert_eq!(
            read(&reference("codes", &[DirectFilter::Tokens, DirectFilter::AsciiId]), &record),
            json!("a-1b-2")
        );
        assert_eq!(
            read(&reference("codes", &[DirectFilter::AsciiId, DirectFilter::Tokens]), &record),
            json!(["a-1b-2"])
        );
    }

    #[test]
    fn a_filtered_reference_over_a_missing_null_or_empty_field_gives_nothing() {
        for filter in [DirectFilter::AsciiId, DirectFilter::Tokens] {
            for record in [json!({}), json!({"code": null}), json!({"code": ""})] {
                assert_eq!(read(&reference("code", &[filter]), &record), JsonValue::Null, "{filter} over {record}");
            }
        }
    }

    #[test]
    fn a_filtered_context_reference_is_not_the_whole_record() {
        assert!(reference("context", &[]).is_whole_record());
        assert!(!reference("context", &[DirectFilter::AsciiId]).is_whole_record());
    }

    #[test]
    fn a_reference_displays_as_a_template_writes_it() {
        assert_eq!(reference("code", &[]).to_string(), "code");
        assert_eq!(
            reference("codes", &[DirectFilter::Tokens, DirectFilter::AsciiId]).to_string(),
            "codes | tokens | ascii_id"
        );
    }
}
