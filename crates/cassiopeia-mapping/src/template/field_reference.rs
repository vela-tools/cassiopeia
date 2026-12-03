use crate::template::{field_path::FieldPath, filter::filter_failure::FilterFailure, reference_filter::ReferenceFilter, template_input::TemplateInput};
use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
use serde_json::Value as JsonValue;
use std::{borrow::Cow, fmt};

/// A plain reference: a field path, followed by the filters Cassiopeia applies itself, such as `id`,
/// `code | ascii_id`, `id | uri_segment`, `t | as_number`, or `name | language_map(language=lang)`.
///
/// It is what one `{{ }}` of a template Cassiopeia resolves without Tera holds, so reading it never
/// enters the engine.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FieldReference {
    /// The field the reference reads.
    path: FieldPath,
    /// The filters applied to the field's value, in the order they are written.
    filters: Vec<ReferenceFilter>,
}

impl FieldReference {
    /// A reference reading `path` and applying `filters` to its value in order.
    #[must_use]
    pub const fn new(path: FieldPath, filters: Vec<ReferenceFilter>) -> FieldReference {
        FieldReference { path, filters }
    }

    /// The field the reference reads.
    #[must_use]
    pub const fn path(&self) -> &FieldPath {
        &self.path
    }

    /// The fields the arguments of the reference's filters read, beside its own path, in the order
    /// the filters are written: the field a `language_map` reads its language from.
    pub fn argument_fields(&self) -> impl Iterator<Item = &FieldPath> {
        self.filters.iter().filter_map(ReferenceFilter::argument_field)
    }

    /// Whether this is the reference an attribute source writes, alone, to take the whole record as
    /// its value: `context` with no filter.
    #[must_use]
    pub fn is_whole_record(&self) -> bool {
        self.filters.is_empty() && self.path.is_whole_record()
    }

    /// Reads the value this reference gives out of a template input, or [`JsonValue::Null`] when
    /// [`value`](Self::value) gives none, counting in `omitted` each null a reading filter leaves
    /// out.
    ///
    /// # Errors
    /// Returns the [`FilterFailure`] of a value a filter cannot take.
    pub fn read(&self, input: TemplateInput<'_>, omitted: &mut OmittedNulls) -> Result<JsonValue, FilterFailure> {
        Ok(self.value(input, omitted)?.map_or(JsonValue::Null, Cow::into_owned))
    }

    /// The value this reference gives in a template input: the field's value with every filter
    /// applied, or `None` when the input does not have the field, counting in `omitted` each null a
    /// reading filter leaves out.
    ///
    /// A filtered reference also gives `None` as soon as a filter would be handed null, or empty
    /// text it does not keep (see [`ReferenceFilter::keeps_empty_text`]), whether the field holds it
    /// or an earlier filter gave it. So `{{ code | ascii_id }}` and `{{ t | as_number }}` name no
    /// value over such a field, as `{{ code }}` names none, `{{ t | as_integer | ascii_id }}` names
    /// none over blank text `as_integer` reads as nothing, and `{{ t | as_string }}` keeps the empty
    /// text the `string` transformation keeps. It gives `None` too when its last filter reads
    /// nothing. An unfiltered reference gives the value borrowed from the input, null and empty text
    /// included.
    ///
    /// # Errors
    /// Returns the [`FilterFailure`] of a value a filter cannot take: a value a reading filter
    /// cannot read, one of a shape `uri_segment`, `language_map` or `percent_decode` cannot take, or
    /// text `percent_decode` cannot decode.
    pub fn value<'a>(&self, input: TemplateInput<'a>, omitted: &mut OmittedNulls) -> Result<Option<Cow<'a, JsonValue>>, FilterFailure> {
        let Some(found) = self.path.lookup(input) else {
            return Ok(None);
        };
        if self.filters.is_empty() {
            return Ok(Some(Cow::Borrowed(found)));
        }

        let mut value = Cow::Borrowed(found);
        for filter in &self.filters {
            if value.is_null() || matches!(value.as_ref(), JsonValue::String(text) if text.is_empty() && !filter.keeps_empty_text()) {
                return Ok(None);
            }
            value = Cow::Owned(filter.apply(value, input, omitted)?);
        }
        Ok(if value.is_null() { None } else { Some(value) })
    }

    /// Whether empty text this reference gives is a value rather than no value: when its last
    /// filter keeps empty text (see [`ReferenceFilter::keeps_empty_text`]), as `{{ t | as_string }}`
    /// does over empty text.
    #[must_use]
    pub fn keeps_empty_text(&self) -> bool {
        self.filters.last().is_some_and(ReferenceFilter::keeps_empty_text)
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
    use crate::{
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::{
            field_path::FieldPath,
            field_reference::FieldReference,
            filter::{direct_filter::DirectFilter, filter_failure::FilterFailure, unfit_value::UnfitValue},
            input_reading::InputReading,
            language_argument::LanguageArgument,
            reference_filter::ReferenceFilter,
            template_input::TemplateInput,
            template_namespaces::TemplateNamespaces,
        },
    };
    use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
    use cassiopeia_uri_template::{non_text_shape::NonTextShape, not_text::NotText};
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use std::borrow::Cow;

    /// A reference to `path` applying `filters`.
    fn reference(path: &str, filters: &[DirectFilter]) -> FieldReference {
        FieldReference::new(
            FieldPath::new(path, TemplateNamespaces::V4),
            filters.iter().copied().map(ReferenceFilter::Direct).collect(),
        )
    }

    /// A reference to `path` applying `language_map` with its language read from `language`, or
    /// without a language.
    fn language_map(path: &str, language: Option<&str>) -> FieldReference {
        let argument = language.map(|field| LanguageArgument::Field(FieldPath::new(field, TemplateNamespaces::V4)));
        FieldReference::new(FieldPath::new(path, TemplateNamespaces::V4), vec![ReferenceFilter::LanguageMap(argument)])
    }

    /// What `reference` reads from `record`, with the nulls its filters left out.
    fn read_counting(reference: &FieldReference, record: &JsonValue) -> (Result<JsonValue, FilterFailure>, OmittedNulls) {
        let mut omitted = OmittedNulls::default();
        let read = reference.read(TemplateInput::new(record, &InputReading::none()), &mut omitted);
        (read, omitted)
    }

    /// What `reference` reads from `record`.
    fn read(reference: &FieldReference, record: &JsonValue) -> JsonValue {
        read_counting(reference, record).0.unwrap()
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
        let variables = InputReading::none();
        let value = reference("code", &[]).value(TemplateInput::new(&record, &variables), &mut OmittedNulls::default());

        assert!(matches!(value, Ok(Some(Cow::Borrowed(found))) if found == "E7W"));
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
        assert_eq!(read(&reference("t", &[DirectFilter::AsNumber]), &json!({"t": "21,5"})), json!(21.5));
        assert_eq!(read(&reference("id", &[DirectFilter::UriSegment]), &json!({"id": "A/17"})), json!("A%2F17"));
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
        assert_eq!(
            read(&reference("stops", &[DirectFilter::Tokens, DirectFilter::AsInteger]), &json!({"stops": "5 12"})),
            json!([5, 12])
        );
    }

    #[test]
    fn a_filtered_reference_over_a_missing_null_or_empty_field_gives_nothing() {
        for filter in [
            DirectFilter::AsciiId,
            DirectFilter::Tokens,
            DirectFilter::UriSegment,
            DirectFilter::AsNumber,
            DirectFilter::AsJson,
        ] {
            for record in [json!({}), json!({"code": null}), json!({"code": ""})] {
                assert_eq!(read(&reference("code", &[filter]), &record), JsonValue::Null, "{filter} over {record}");
            }
        }
    }

    #[test]
    fn as_string_keeps_empty_text_and_gives_nothing_over_a_missing_or_null_field() {
        let as_string = reference("t", &[DirectFilter::AsString]);

        assert_eq!(read(&as_string, &json!({"t": ""})), json!(""));
        assert_eq!(read(&as_string, &json!({"t": null})), JsonValue::Null);
        assert_eq!(read(&as_string, &json!({})), JsonValue::Null);
    }

    #[test]
    fn a_reading_filter_that_reads_nothing_gives_nothing() {
        let variables = InputReading::none();
        let record = json!({"t": "  "});
        let value = reference("t", &[DirectFilter::AsInteger]).value(TemplateInput::new(&record, &variables), &mut OmittedNulls::default());

        assert_eq!(value, Ok(None));
    }

    #[test]
    fn a_filter_that_reads_nothing_ends_the_chain_with_nothing() {
        let record = json!({"t": "  "});

        for filters in [
            [DirectFilter::AsInteger, DirectFilter::AsciiId],
            [DirectFilter::AsInteger, DirectFilter::Tokens],
            [DirectFilter::AsJson, DirectFilter::AsString],
        ] {
            assert_eq!(read(&reference("t", &filters), &record), JsonValue::Null, "{filters:?}");
        }
    }

    #[test]
    fn empty_text_a_filter_gives_ends_the_chain_unless_the_next_filter_keeps_it() {
        let record = json!({"t": ""});

        assert_eq!(
            read(&reference("t", &[DirectFilter::AsString, DirectFilter::AsciiId]), &record),
            JsonValue::Null
        );
        assert_eq!(read(&reference("t", &[DirectFilter::AsString, DirectFilter::AsString]), &record), json!(""));
    }

    #[test]
    fn only_a_reference_ending_in_as_string_keeps_empty_text() {
        assert!(reference("t", &[DirectFilter::AsString]).keeps_empty_text());
        assert!(reference("t", &[DirectFilter::AsciiId, DirectFilter::AsString]).keeps_empty_text());
        assert!(!reference("t", &[DirectFilter::AsString, DirectFilter::AsciiId]).keeps_empty_text());
        assert!(!reference("t", &[]).keeps_empty_text());
    }

    #[test]
    fn a_value_a_reading_filter_cannot_read_is_refused() {
        assert_eq!(
            read_counting(&reference("t", &[DirectFilter::AsInteger]), &json!({"t": "abc"})).0,
            Err(FilterFailure::Refused(ValueRefusal::unusable(RequiredValue::Integer, "abc")))
        );
    }

    #[test]
    fn a_value_uri_segment_cannot_encode_fails_naming_its_shape() {
        assert_eq!(
            read_counting(&reference("id", &[DirectFilter::UriSegment]), &json!({"id": {"a": 1}})).0,
            Err(FilterFailure::Unfit(UnfitValue::NotUriText(NotText(NonTextShape::Object))))
        );
    }

    #[test]
    fn language_map_reads_its_language_from_the_record_beside_the_field() {
        let reference = language_map("name", Some("lang"));

        assert_eq!(read(&reference, &json!({"name": "Središče", "lang": "sl"})), json!({"sl": "Središče"}));
        assert_eq!(read(&reference, &json!({"name": "Center"})), json!({"@none": "Center"}));
        assert_eq!(
            reference.argument_fields().collect::<Vec<_>>(),
            [&FieldPath::new("lang", TemplateNamespaces::V4)]
        );
    }

    #[test]
    fn language_map_over_a_missing_null_blank_or_empty_field_gives_nothing() {
        for record in [
            json!({}),
            json!({"name": null}),
            json!({"name": ""}),
            json!({"name": "  "}),
            json!({"name": []}),
        ] {
            assert_eq!(read(&language_map("name", Some("lang")), &record), JsonValue::Null, "{record}");
        }
    }

    #[test]
    fn a_reference_whose_filters_take_no_argument_reads_no_other_field() {
        assert_eq!(reference("code", &[DirectFilter::AsciiId]).argument_fields().count(), 0);
        assert_eq!(language_map("name", None).argument_fields().count(), 0);
    }

    #[test]
    fn the_nulls_a_reading_filter_leaves_out_are_counted() {
        let (read, omitted) = read_counting(&reference("tags", &[DirectFilter::AsString]), &json!({"tags": ["a", null]}));

        assert_eq!(read, Ok(json!(r#"["a"]"#)));
        assert_eq!(omitted.array_items, 1);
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
        assert_eq!(reference("t", &[DirectFilter::AsNumber]).to_string(), "t | as_number");
        assert_eq!(language_map("name", Some("lang")).to_string(), "name | language_map(language=lang)");
    }
}
