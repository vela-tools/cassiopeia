use crate::template::{
    filter::{ascii_id::ascii_id_of, tokens::collect_tokens},
    registrar::Registrar,
};
use serde_json::Value as JsonValue;
use strum::{Display, EnumIter, EnumString, IntoEnumIterator, IntoStaticStr};
use tera::{Error, Kwargs, State, TeraResult, Value};

/// A filter Cassiopeia applies itself when it follows a plain reference, as in `{{ code | ascii_id
/// }}`, and that is registered with Tera for every other template.
///
/// These filters exist to reproduce what an identity and a `ListRelationship` do to the value they
/// read, and both treat a missing, null or empty field as no value. A filter Tera runs fails over a
/// missing field instead, so a plain reference followed only by these filters is read without Tera
/// and resolves to nothing over such a field, as the plain reference alone does. Both paths run
/// [`apply`](DirectFilter::apply), so each rule exists once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, EnumIter, EnumString, IntoStaticStr)]
// A filter is named in the snake_case every Tera filter name uses.
#[strum(serialize_all = "snake_case")]
pub enum DirectFilter {
    /// `ascii_id`: cleans the value into an identifier segment exactly as an identity cleans its
    /// name (see [`ascii_id`](crate::template::filter::ascii_id::ascii_id)).
    AsciiId,
    /// `tokens`: splits the value into identifiers exactly as a `ListRelationship` splits its
    /// source (see [`collect_tokens`]).
    Tokens,
}

impl DirectFilter {
    /// The value this filter gives for `value`: text for `ascii_id`, an array of text for `tokens`.
    #[must_use]
    pub fn apply(self, value: &JsonValue) -> JsonValue {
        match self {
            DirectFilter::AsciiId => JsonValue::String(ascii_id_of(value)),
            DirectFilter::Tokens => {
                let mut tokens = Vec::new();
                collect_tokens(value, &mut tokens);
                JsonValue::Array(tokens.into_iter().map(JsonValue::String).collect())
            }
        }
    }

    /// Applies this filter to a value inside a template Tera renders.
    fn apply_in_engine(self, value: &Value) -> TeraResult<Value> {
        let read = serde_json::to_value(value).map_err(|error| Error::message(format!("`{self}` cannot read the {} value: {error}", value.name())))?;
        Value::try_from_serializable(&self.apply(&read))
    }
}

/// Registers every [`DirectFilter`] on a Tera engine under its name.
pub fn register(registrar: &mut Registrar) {
    for filter in DirectFilter::iter() {
        registrar.filter(filter.into(), move |value: &Value, _kwargs: Kwargs, _state: &State| -> TeraResult<Value> {
            filter.apply_in_engine(value)
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::template::{
        filter::direct_filter::{DirectFilter, register},
        registrar::Registrar,
    };
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use tera::{Context, Value};

    /// Renders `template` with `value` bound to `value`.
    fn render(template: &str, value: Value) -> String {
        let mut registrar = Registrar::with_engine_builtins();
        register(&mut registrar);
        let (mut tera, _) = registrar.finish();
        tera.add_raw_template("t", template).unwrap();

        let mut context = Context::new();
        context.insert_value("value", value);

        tera.render("t", &context).unwrap()
    }

    #[test]
    fn a_filter_parses_from_and_renders_as_its_template_name() {
        assert_eq!("ascii_id".parse::<DirectFilter>().ok(), Some(DirectFilter::AsciiId));
        assert_eq!("tokens".parse::<DirectFilter>().ok(), Some(DirectFilter::Tokens));
        assert_eq!(<&str>::from(DirectFilter::AsciiId), "ascii_id");
        assert_eq!(DirectFilter::Tokens.to_string(), "tokens");
    }

    #[test]
    fn a_name_that_is_no_direct_filter_does_not_parse() {
        for name in ["upper", "asciiId", "ascii-id", "Tokens", " tokens"] {
            assert!(name.parse::<DirectFilter>().is_err(), "{name}");
        }
    }

    #[test]
    fn ascii_id_gives_text_and_tokens_an_array() {
        assert_eq!(DirectFilter::AsciiId.apply(&json!("E 7/W")), json!("E7W"));
        assert_eq!(DirectFilter::Tokens.apply(&json!("744 777, 320")), json!(["744", "777", "320"]));
    }

    #[test]
    fn ascii_id_runs_inside_a_template_tera_renders() {
        assert_eq!(render("{{ value | ascii_id | lower }}", Value::from("München Hbf")), "munchenhbf");
    }

    #[test]
    fn ascii_id_reads_a_number_tera_holds_as_its_json_text() {
        assert_eq!(render("{{ value | ascii_id }}", Value::from(1.5)), "15");
        assert_eq!(render("{{ value | ascii_id }}", Value::from(true)), "true");
    }

    #[test]
    fn tokens_runs_inside_a_template_tera_renders() {
        assert_eq!(render("{{ value | tokens | length }}", Value::from("744 777, 320")), "3");
        assert_eq!(render("{{ value | tokens | first }}", Value::from(" 744 ,, 777 ")), "744");
    }

    #[test]
    fn tokens_reads_an_array_tera_holds() {
        let codes = Value::from(vec![Value::from("744"), Value::from(320), Value::none(), Value::from(true)]);

        assert_eq!(render("{{ value | tokens | join(sep='+') }}", codes), "744+320");
    }

    #[test]
    fn a_null_tera_holds_gives_empty_text_and_no_token() {
        assert_eq!(render("{{ value | ascii_id }}", Value::none()), "");
        assert_eq!(render("{{ value | tokens | length }}", Value::none()), "0");
    }
}
