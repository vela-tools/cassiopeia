use crate::template::{field_path::FieldPath, filter::written_language::WrittenLanguage, template_input::TemplateInput};
use std::fmt;

/// The `language` argument `language_map` is given in a plain reference: the language of the text
/// the reference reads.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LanguageArgument {
    /// A language the template writes, as in `language='en'`.
    Written(WrittenLanguage<'static>),
    /// A field the language is read from, as in `language=lang`.
    Field(FieldPath),
}

impl LanguageArgument {
    /// The language this argument names in `input`, or `None` when it names none: a field the input
    /// does not have, or holds as null or blank text (see [`WrittenLanguage::of`]).
    #[must_use]
    pub fn language<'a>(&'a self, input: TemplateInput<'a>) -> Option<WrittenLanguage<'a>> {
        match self {
            LanguageArgument::Written(language) => Some(language.borrowed()),
            LanguageArgument::Field(path) => path.lookup(input).and_then(WrittenLanguage::of),
        }
    }

    /// The field this argument reads, if it reads one.
    #[must_use]
    pub const fn field(&self) -> Option<&FieldPath> {
        match self {
            LanguageArgument::Written(_) => None,
            LanguageArgument::Field(path) => Some(path),
        }
    }
}

/// Displays the argument's value as a template writes it: a written language quoted, in double
/// quotes when it holds a single one, and a field as [`FieldPath`] displays it. A derive cannot pick
/// the quote by the text, so this is written by hand.
impl fmt::Display for LanguageArgument {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LanguageArgument::Written(language) if language.as_str().contains('\'') => write!(formatter, "\"{language}\""),
            LanguageArgument::Written(language) => write!(formatter, "'{language}'"),
            LanguageArgument::Field(path) => write!(formatter, "{path}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::template::{
        field_path::FieldPath,
        filter::written_language::WrittenLanguage,
        input_reading::InputReading,
        language_argument::LanguageArgument,
        template_input::TemplateInput,
        template_namespaces::TemplateNamespaces,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    /// The language `argument` names over `record`, as text.
    fn language(argument: &LanguageArgument, record: &JsonValue) -> Option<String> {
        argument
            .language(TemplateInput::new(record, &InputReading::none()))
            .map(|language| language.to_string())
    }

    /// The argument reading the field `path`.
    fn field(path: &str) -> LanguageArgument {
        LanguageArgument::Field(FieldPath::new(path, TemplateNamespaces::Entities))
    }

    #[test]
    fn a_written_language_names_itself_over_any_record() {
        let written = LanguageArgument::Written(WrittenLanguage::named("en").unwrap());

        assert_eq!(language(&written, &json!({})).as_deref(), Some("en"));
        assert_eq!(written.field(), None);
    }

    #[test]
    fn a_field_names_the_language_the_record_holds_in_it() {
        assert_eq!(language(&field("lang"), &json!({"lang": "sl"})).as_deref(), Some("sl"));
        assert_eq!(language(&field("system.lang"), &json!({"system": {"lang": "de"}})).as_deref(), Some("de"));
        assert_eq!(field("lang").field(), Some(&FieldPath::new("lang", TemplateNamespaces::Entities)));
    }

    #[test]
    fn a_field_the_record_does_not_have_or_holds_as_null_or_blank_names_no_language() {
        for record in [json!({}), json!({"lang": null}), json!({"lang": " "})] {
            assert_eq!(language(&field("lang"), &record), None, "{record}");
        }
    }

    #[test]
    fn an_argument_displays_as_a_template_writes_its_value() {
        assert_eq!(LanguageArgument::Written(WrittenLanguage::named("en").unwrap()).to_string(), "'en'");
        assert_eq!(LanguageArgument::Written(WrittenLanguage::named("it's").unwrap()).to_string(), "\"it's\"");
        assert_eq!(field("lang").to_string(), "lang");
    }
}
