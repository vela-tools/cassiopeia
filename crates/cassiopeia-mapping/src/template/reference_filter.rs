use crate::template::{
    field_path::FieldPath,
    filter::{
        direct_filter::DirectFilter,
        filter_failure::FilterFailure,
        language_map::{LANGUAGE, LANGUAGE_MAP, language_map},
    },
    language_argument::LanguageArgument,
    template_input::TemplateInput,
};
use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
use serde_json::Value as JsonValue;
use std::{borrow::Cow, fmt};

/// One filter a plain reference applies to the value it reads, which Cassiopeia applies itself, as
/// the filter of the same name does inside a template Tera renders.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ReferenceFilter {
    /// A filter that takes no argument, such as `ascii_id` or `as_number`.
    Direct(DirectFilter),
    /// `language_map`, with the `language` argument it is given, if any.
    LanguageMap(Option<LanguageArgument>),
}

impl ReferenceFilter {
    /// The value this filter gives for `value`, read in `input`, counting in `omitted` each null a
    /// reading filter leaves out of it (see [`DirectFilter::apply`] and [`language_map`]).
    ///
    /// # Errors
    /// Returns the [`FilterFailure`] of a value the filter cannot take.
    pub fn apply(&self, value: Cow<'_, JsonValue>, input: TemplateInput<'_>, omitted: &mut OmittedNulls) -> Result<JsonValue, FilterFailure> {
        match self {
            ReferenceFilter::Direct(filter) => filter.apply(value, omitted),
            // The map is built from the value, and the record keeps its own.
            ReferenceFilter::LanguageMap(language) => Ok(language_map(
                value.into_owned(),
                language.as_ref().and_then(|language| language.language(input)),
            )?),
        }
    }

    /// Whether this filter reads empty text as a value rather than as a field the record does not
    /// carry (see [`DirectFilter::keeps_empty_text`]); `language_map` reads it as no text.
    #[must_use]
    pub const fn keeps_empty_text(&self) -> bool {
        match self {
            ReferenceFilter::Direct(filter) => filter.keeps_empty_text(),
            ReferenceFilter::LanguageMap(_) => false,
        }
    }

    /// The field this filter's argument reads, beside the field the reference reads, if any.
    #[must_use]
    pub const fn argument_field(&self) -> Option<&FieldPath> {
        match self {
            ReferenceFilter::Direct(_) | ReferenceFilter::LanguageMap(None) => None,
            ReferenceFilter::LanguageMap(Some(language)) => language.field(),
        }
    }
}

/// Displays the filter as a template writes it: its name, and `language_map`'s argument when it is
/// given one. A derive cannot write the argument only when there is one, so this is written by hand.
impl fmt::Display for ReferenceFilter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReferenceFilter::Direct(filter) => write!(formatter, "{filter}"),
            ReferenceFilter::LanguageMap(None) => formatter.write_str(LANGUAGE_MAP),
            ReferenceFilter::LanguageMap(Some(language)) => write!(formatter, "{LANGUAGE_MAP}({LANGUAGE}={language})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::{
            field_path::FieldPath,
            filter::{direct_filter::DirectFilter, filter_failure::FilterFailure, unfit_value::UnfitValue, written_language::WrittenLanguage},
            input_reading::InputReading,
            language_argument::LanguageArgument,
            reference_filter::ReferenceFilter,
            template_input::TemplateInput,
            template_namespaces::TemplateNamespaces,
        },
    };
    use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
    use cassiopeia_uri_template::non_text_shape::NonTextShape;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use std::borrow::Cow;

    /// What `filter` gives for `value` read in `record`.
    fn applied(filter: &ReferenceFilter, value: JsonValue, record: &JsonValue) -> Result<JsonValue, FilterFailure> {
        filter.apply(
            Cow::Owned(value),
            TemplateInput::new(record, &InputReading::none()),
            &mut OmittedNulls::default(),
        )
    }

    /// `language_map` reading its language from the field `path`.
    fn language_from(path: &str) -> ReferenceFilter {
        ReferenceFilter::LanguageMap(Some(LanguageArgument::Field(FieldPath::new(path, TemplateNamespaces::Entities))))
    }

    /// `language_map` given the language `language`.
    fn written(language: &str) -> ReferenceFilter {
        ReferenceFilter::LanguageMap(Some(LanguageArgument::Written(WrittenLanguage::named(language).unwrap().into_owned())))
    }

    #[test]
    fn a_direct_filter_gives_what_it_gives_alone() {
        let ascii_id = ReferenceFilter::Direct(DirectFilter::AsciiId);

        assert_eq!(applied(&ascii_id, json!("E 7/W"), &json!({})), Ok(json!("E7W")));
        assert_eq!(
            applied(&ReferenceFilter::Direct(DirectFilter::AsInteger), json!("abc"), &json!({})),
            Err(FilterFailure::Refused(ValueRefusal::unusable(RequiredValue::Integer, "abc")))
        );
    }

    #[test]
    fn language_map_keys_a_text_by_its_written_or_read_language() {
        assert_eq!(applied(&written("en"), json!("Center"), &json!({})), Ok(json!({"en": "Center"})));
        assert_eq!(
            applied(&language_from("lang"), json!("Središče"), &json!({"lang": "sl"})),
            Ok(json!({"sl": "Središče"}))
        );
        assert_eq!(applied(&language_from("lang"), json!("Center"), &json!({})), Ok(json!({"@none": "Center"})));
        assert_eq!(
            applied(&ReferenceFilter::LanguageMap(None), json!("Center"), &json!({})),
            Ok(json!({"@none": "Center"}))
        );
    }

    #[test]
    fn language_map_refuses_a_number_naming_its_shape() {
        assert_eq!(
            applied(&ReferenceFilter::LanguageMap(None), json!(7), &json!({})),
            Err(FilterFailure::Unfit(UnfitValue::NotLocalizable(NonTextShape::Number)))
        );
    }

    #[test]
    fn only_a_direct_filter_reading_like_string_keeps_empty_text() {
        assert!(ReferenceFilter::Direct(DirectFilter::AsString).keeps_empty_text());
        assert!(!ReferenceFilter::Direct(DirectFilter::AsciiId).keeps_empty_text());
        assert!(!written("en").keeps_empty_text());
    }

    #[test]
    fn only_a_language_read_from_a_field_reads_a_field() {
        assert_eq!(
            language_from("lang").argument_field(),
            Some(&FieldPath::new("lang", TemplateNamespaces::Entities))
        );
        assert_eq!(written("en").argument_field(), None);
        assert_eq!(ReferenceFilter::LanguageMap(None).argument_field(), None);
        assert_eq!(ReferenceFilter::Direct(DirectFilter::Tokens).argument_field(), None);
    }

    #[test]
    fn a_filter_displays_as_a_template_writes_it() {
        assert_eq!(ReferenceFilter::Direct(DirectFilter::UriSegment).to_string(), "uri_segment");
        assert_eq!(ReferenceFilter::LanguageMap(None).to_string(), "language_map");
        assert_eq!(written("en").to_string(), "language_map(language='en')");
        assert_eq!(language_from("lang").to_string(), "language_map(language=lang)");
    }
}
