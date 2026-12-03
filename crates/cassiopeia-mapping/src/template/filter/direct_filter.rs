use crate::{
    conversion::{
        property_conversion::PropertyConversion,
        value_reading::{IdentifierReading, ValueReading},
    },
    template::{
        filter::{
            ascii_id::ascii_id_of,
            filter_failure::FilterFailure,
            percent_decode::percent_decode,
            reading::read_as,
            tokens::collect_tokens,
            unfit_value::UnfitValue,
            uri_segment::uri_segment,
        },
        reading_log,
        registrar::Registrar,
    },
};
use cassiopeia_geometry::target::GeometryTarget;
use cassiopeia_ngsi_ld::value::{omitted_nulls::OmittedNulls, time_reading::TimeReading};
use serde_json::Value as JsonValue;
use std::borrow::Cow;
use strum::{Display, EnumIter, EnumString, IntoEnumIterator, IntoStaticStr};
use tera::{Error, Kwargs, State, TeraResult, Value};

/// A filter Cassiopeia applies itself when it follows a plain reference, as in `{{ code | ascii_id
/// }}` or `{{ t | as_number }}`, and that is registered with Tera for every other template.
///
/// What these filters share is where their rule runs: Cassiopeia runs it itself after a plain
/// reference, and Tera runs the same rule everywhere else, since both paths run
/// [`apply`](DirectFilter::apply). `ascii_id` and `tokens` do what an identity and a
/// `ListRelationship` do, `uri_segment` what a URI template does to a value it inserts, each reading
/// filter what the transformation it reads like does, and `percent_decode` undoes the
/// percent-encoding a source's producer applied. All of them treat a missing or null field as no
/// value, and all but `as_string` treat empty text that way too. A filter Tera runs fails over a
/// missing field instead, so a plain reference followed only by these filters is read without Tera
/// and resolves to nothing over such a field, as the plain reference alone does. None of them takes
/// an argument.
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
    /// `uri_segment`: encodes the value exactly as a URI template encodes a value it inserts into
    /// its literal text (see [`uri_segment`]).
    UriSegment,
    /// `percent_decode`: turns percent-encoded text back into the text it encodes (see
    /// [`percent_decode`]).
    PercentDecode,
    /// `as_string`: reads the value as the `string` transformation does: text as it is, and any
    /// other value as its compact JSON text.
    AsString,
    /// `as_number`: reads the value as the `float` transformation does, an array item by item.
    AsNumber,
    /// `as_integer`: reads the value as the `integer` transformation does, an array item by item.
    AsInteger,
    /// `as_boolean`: reads the value as the `boolean` transformation does, an array item by item.
    AsBoolean,
    /// `as_json`: reads the value as the `json` transformation does: text as the JSON it encodes.
    AsJson,
    /// `as_array`: gathers the value into one array as the `array` transformation does.
    AsArray,
    /// `as_object`: reads the value as the `object` transformation does.
    AsObject,
    /// `as_iri`: reads the value as the `iri` transformation does, an array item by item.
    AsIri,
    /// `as_urn`: reads the value as the `urn` transformation does, an array item by item.
    AsUrn,
    /// `as_geometry`: reads the value as the `geometry` transformation does.
    AsGeometry,
}

/// What a [`DirectFilter`] does to the value it is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FilterWork {
    /// Cleans the value into an identifier segment.
    Clean,
    /// Splits the value into identifiers.
    Split,
    /// Encodes the value as a URI template encodes a value it inserts.
    Encode,
    /// Percent-decodes the value.
    Decode,
    /// Reads the value as a `Property` declaring this reading reads its value.
    Read(PropertyConversion),
}

impl DirectFilter {
    /// What this filter does, the one place each reading filter is tied to its reading.
    const fn work(self) -> FilterWork {
        match self {
            DirectFilter::AsciiId => FilterWork::Clean,
            DirectFilter::Tokens => FilterWork::Split,
            DirectFilter::UriSegment => FilterWork::Encode,
            DirectFilter::PercentDecode => FilterWork::Decode,
            DirectFilter::AsString => FilterWork::Read(PropertyConversion::One(ValueReading::Text)),
            DirectFilter::AsNumber => FilterWork::Read(PropertyConversion::One(ValueReading::Float)),
            DirectFilter::AsInteger => FilterWork::Read(PropertyConversion::One(ValueReading::Integer)),
            DirectFilter::AsBoolean => FilterWork::Read(PropertyConversion::One(ValueReading::Boolean)),
            DirectFilter::AsJson => FilterWork::Read(PropertyConversion::One(ValueReading::Json)),
            DirectFilter::AsArray => FilterWork::Read(PropertyConversion::Array),
            DirectFilter::AsObject => FilterWork::Read(PropertyConversion::One(ValueReading::Object)),
            DirectFilter::AsIri => FilterWork::Read(PropertyConversion::One(ValueReading::Identifier(IdentifierReading::Iri))),
            DirectFilter::AsUrn => FilterWork::Read(PropertyConversion::One(ValueReading::Identifier(IdentifierReading::Urn))),
            DirectFilter::AsGeometry => FilterWork::Read(PropertyConversion::One(ValueReading::Geometry(GeometryTarget::Preserve))),
        }
    }

    /// The reading a reading filter reads its value with, as a `Property` declaring it reads its
    /// value, or `None` for `ascii_id`, `tokens`, `uri_segment` and `percent_decode`, which read no
    /// value that way.
    #[must_use]
    pub const fn reading(self) -> Option<PropertyConversion> {
        match self.work() {
            FilterWork::Read(reading) => Some(reading),
            FilterWork::Clean | FilterWork::Split | FilterWork::Encode | FilterWork::Decode => None,
        }
    }

    /// The value this filter gives for `value`, counting in `omitted` each null a reading filter
    /// leaves out of it: text for `ascii_id`, an array of text for `tokens`, text for `uri_segment`
    /// and `percent_decode` and null for null, and what the transformation reads for a reading
    /// filter (see [`read_as`]), null when it reads nothing.
    ///
    /// # Errors
    /// Returns [`FilterFailure::Refused`] for a value a reading filter cannot read, as its
    /// transformation refuses it, [`FilterFailure::Unfit`] for a value `uri_segment` cannot encode,
    /// as a URI template refuses to insert it, or that is no text `percent_decode` could decode, and
    /// [`FilterFailure::NotUtf8`] for text `percent_decode` decodes to bytes that are no UTF-8.
    pub fn apply(self, value: Cow<'_, JsonValue>, omitted: &mut OmittedNulls) -> Result<JsonValue, FilterFailure> {
        match self.work() {
            FilterWork::Clean => Ok(JsonValue::String(ascii_id_of(&value))),
            FilterWork::Split => {
                let mut tokens = Vec::new();
                collect_tokens(&value, &mut tokens);
                Ok(JsonValue::Array(tokens.into_iter().map(JsonValue::String).collect()))
            }
            FilterWork::Encode => Ok(uri_segment(&value).map_err(UnfitValue::from)?),
            FilterWork::Decode => percent_decode(value),
            // A reading consumes the value it reads, and the record keeps its own.
            FilterWork::Read(reading) => Ok(read_as(reading, value.into_owned(), TimeReading::default(), omitted)?),
        }
    }

    /// Whether every value this filter gives can be inserted into a URI as text: `ascii_id`,
    /// `uri_segment`, `percent_decode` and the readings that give text or a number can, while
    /// `tokens` and `as_array` give an array, `as_object` and `as_geometry` an object, and
    /// `as_boolean` a boolean, none of which a URI is made of. `as_json` gives whatever the text
    /// encodes, so only the value it gives tells.
    #[must_use]
    pub const fn gives_uri_text(self) -> bool {
        match self {
            DirectFilter::AsciiId
            | DirectFilter::UriSegment
            | DirectFilter::PercentDecode
            | DirectFilter::AsString
            | DirectFilter::AsNumber
            | DirectFilter::AsInteger
            | DirectFilter::AsJson
            | DirectFilter::AsIri
            | DirectFilter::AsUrn => true,
            DirectFilter::Tokens | DirectFilter::AsBoolean | DirectFilter::AsArray | DirectFilter::AsObject | DirectFilter::AsGeometry => false,
        }
    }

    /// Whether this filter reads empty text as a value, rather than as a field the record does not
    /// carry: only a filter reading like `string`, since the text reading is the one reading that
    /// keeps blank text (see
    /// [`read_value`](crate::reading::value_reader::read_value)).
    #[must_use]
    pub const fn keeps_empty_text(self) -> bool {
        match self.work() {
            FilterWork::Read(reading) => matches!(reading, PropertyConversion::One(ValueReading::Text)),
            FilterWork::Clean | FilterWork::Split | FilterWork::Encode | FilterWork::Decode => false,
        }
    }

    /// Whether this filter fails over a field the record does not have inside a template Tera
    /// renders, as Tera's own filters do, rather than reading it as null: `ascii_id`, `tokens` and
    /// `uri_segment`, whose result names identifiers, since an identifier built around a missing
    /// value, such as `urn:ngsi-ld:Station:`, would name an entity the source never described, and
    /// `percent_decode`, which rewrites text as Tera's own text filters do. A reading filter reads a
    /// missing field as nothing, as its transformation reads a missing value.
    const fn fails_over_undefined(self) -> bool {
        match self.work() {
            FilterWork::Clean | FilterWork::Split | FilterWork::Encode | FilterWork::Decode => true,
            FilterWork::Read(_) => false,
        }
    }

    /// Applies this filter to a value inside a template Tera renders, writing the nulls it leaves
    /// out, and a value a reading filter refuses, into the reading log of the render (see
    /// [`reading_log`]).
    ///
    /// A value `uri_segment` or `percent_decode` cannot take, text `percent_decode` cannot decode,
    /// and a field the record does not have that `ascii_id`, `tokens`, `uri_segment` or
    /// `percent_decode` reads (see the private `fails_over_undefined`), are not written into the
    /// log: each fails the render as any other failure of the template does, which the run counts as
    /// one. The failure over a missing field names Tera's `undefined`, so the hint names the field.
    ///
    /// # Errors
    /// Returns Tera's error for an argument the filter was given, since it takes none, for a value
    /// it cannot take, and for text it cannot decode.
    fn apply_in_engine(self, value: &Value, kwargs: &Kwargs) -> TeraResult<Value> {
        if kwargs.iter().next().is_some() {
            return Err(Error::message(format!("`{self}` takes no arguments")));
        }
        if value.is_undefined() && self.fails_over_undefined() {
            return Err(Error::message(format!("`{self}` was given `{}`: the field it reads is missing", value.name())));
        }
        let read = serde_json::to_value(value).map_err(|error| Error::message(format!("`{self}` cannot read the {} value: {error}", value.name())))?;
        let mut omitted = OmittedNulls::default();
        let applied = self.apply(Cow::Owned(read), &mut omitted);
        reading_log::count(omitted);

        match applied {
            Ok(json) => Value::try_from_serializable(&json),
            Err(FilterFailure::Refused(refusal)) => {
                let message = format!("`{self}` could not read the value it was given: {refusal}");
                reading_log::refuse(refusal);
                Err(Error::message(message))
            }
            Err(FilterFailure::Unfit(unfit)) => Err(Error::message(format!("`{self}` could not take the value it was given: {unfit}"))),
            Err(FilterFailure::NotUtf8(not_utf8)) => Err(Error::message(format!("`{self}` could not decode the value it was given: {not_utf8}"))),
        }
    }
}

/// Registers every [`DirectFilter`] on a Tera engine under its name.
pub fn register(registrar: &mut Registrar) {
    for filter in DirectFilter::iter() {
        registrar.filter(filter.into(), move |value: &Value, kwargs: Kwargs, _state: &State| -> TeraResult<Value> {
            filter.apply_in_engine(value, &kwargs)
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        conversion::{
            property_conversion::PropertyConversion,
            value_reading::{IdentifierReading, ValueReading},
        },
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::{
            filter::{
                direct_filter::{DirectFilter, register},
                filter_failure::FilterFailure,
                unfit_value::UnfitValue,
            },
            reading_log::during,
            registrar::Registrar,
        },
    };
    use cassiopeia_geometry::target::GeometryTarget;
    use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
    use cassiopeia_uri_template::{non_text_shape::NonTextShape, not_text::NotText};
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use std::borrow::Cow;
    use strum::IntoEnumIterator;
    use tera::{Context, Value};

    /// Renders `template` with `value` bound to `value`.
    fn rendered(template: &str, value: Value) -> Result<String, tera::Error> {
        let mut registrar = Registrar::with_engine_builtins();
        register(&mut registrar);
        let (mut tera, _) = registrar.finish();
        tera.add_raw_template("t", template).unwrap();

        let mut context = Context::new();
        context.insert_value("value", value);

        tera.render("t", &context)
    }

    /// Renders `template` with `value` bound to `value`, expecting it to render.
    fn render(template: &str, value: Value) -> String {
        rendered(template, value).unwrap()
    }

    /// What `filter` gives for `value`.
    fn apply(filter: DirectFilter, value: JsonValue) -> Result<JsonValue, FilterFailure> {
        filter.apply(Cow::Owned(value), &mut OmittedNulls::default())
    }

    #[test]
    fn a_filter_parses_from_and_renders_as_its_template_name() {
        assert_eq!("ascii_id".parse::<DirectFilter>().ok(), Some(DirectFilter::AsciiId));
        assert_eq!("tokens".parse::<DirectFilter>().ok(), Some(DirectFilter::Tokens));
        assert_eq!("uri_segment".parse::<DirectFilter>().ok(), Some(DirectFilter::UriSegment));
        assert_eq!("percent_decode".parse::<DirectFilter>().ok(), Some(DirectFilter::PercentDecode));
        assert_eq!(<&str>::from(DirectFilter::AsciiId), "ascii_id");
        assert_eq!(DirectFilter::Tokens.to_string(), "tokens");
        assert_eq!(DirectFilter::UriSegment.to_string(), "uri_segment");
        assert_eq!(DirectFilter::PercentDecode.to_string(), "percent_decode");
    }

    #[test]
    fn each_reading_filter_is_named_as_its_reading() {
        assert_eq!(
            DirectFilter::iter().map(|filter| filter.to_string()).collect::<Vec<_>>(),
            [
                "ascii_id",
                "tokens",
                "uri_segment",
                "percent_decode",
                "as_string",
                "as_number",
                "as_integer",
                "as_boolean",
                "as_json",
                "as_array",
                "as_object",
                "as_iri",
                "as_urn",
                "as_geometry",
            ]
        );
    }

    #[test]
    fn a_name_that_is_no_direct_filter_does_not_parse() {
        for name in [
            "upper",
            "asciiId",
            "ascii-id",
            "Tokens",
            " tokens",
            "uriSegment",
            "uri-segment",
            "percentDecode",
            "percent-decode",
            "as_float",
            "asNumber",
            "int",
        ] {
            assert!(name.parse::<DirectFilter>().is_err(), "{name}");
        }
    }

    #[test]
    fn ascii_id_gives_text_and_tokens_an_array() {
        assert_eq!(apply(DirectFilter::AsciiId, json!("E 7/W")), Ok(json!("E7W")));
        assert_eq!(apply(DirectFilter::Tokens, json!("744 777, 320")), Ok(json!(["744", "777", "320"])));
    }

    #[test]
    fn uri_segment_gives_the_text_a_uri_template_inserts() {
        assert_eq!(apply(DirectFilter::UriSegment, json!("A/17")), Ok(json!("A%2F17")));
        assert_eq!(apply(DirectFilter::UriSegment, json!(2.5)), Ok(json!("2.5")));
        assert_eq!(apply(DirectFilter::UriSegment, json!(null)), Ok(JsonValue::Null));
    }

    #[test]
    fn uri_segment_fails_over_a_value_that_is_no_text_naming_its_shape() {
        assert_eq!(
            apply(DirectFilter::UriSegment, json!([1])),
            Err(FilterFailure::Unfit(UnfitValue::NotUriText(NotText(NonTextShape::Array))))
        );
    }

    #[test]
    fn a_reading_filter_fails_over_a_value_it_cannot_read_with_its_refusal() {
        assert_eq!(
            apply(DirectFilter::AsInteger, json!("abc")),
            Err(FilterFailure::Refused(ValueRefusal::unusable(RequiredValue::Integer, "abc")))
        );
    }

    #[test]
    fn each_reading_filter_gives_what_its_transformation_reads() {
        for (filter, value, read) in [
            (DirectFilter::AsString, json!(7), json!("7")),
            (DirectFilter::AsNumber, json!("21,5"), json!(21.5)),
            (DirectFilter::AsInteger, json!("7.9"), json!(7)),
            (DirectFilter::AsBoolean, json!("Yes"), json!(true)),
            (DirectFilter::AsJson, json!(r#"{"a":1}"#), json!({"a": 1})),
            (DirectFilter::AsArray, json!("[1,2]"), json!([1, 2])),
            (DirectFilter::AsObject, json!(r#"{"a":null}"#), json!({"a": null})),
            (DirectFilter::AsIri, json!(" HTTP://Example.org/a "), json!("http://example.org/a")),
            (DirectFilter::AsUrn, json!("URN:Ex:a"), json!("urn:ex:a")),
            (
                DirectFilter::AsGeometry,
                json!(r#"{"type":"Point","coordinates":[9.17,45.47]}"#),
                json!({"type": "Point", "coordinates": [9.17, 45.47]}),
            ),
        ] {
            assert_eq!(apply(filter, value), Ok(read), "{filter}");
        }
    }

    #[test]
    fn each_reading_filter_reads_like_one_property_reading() {
        for (filter, reading) in [
            (DirectFilter::AsciiId, None),
            (DirectFilter::Tokens, None),
            (DirectFilter::UriSegment, None),
            (DirectFilter::PercentDecode, None),
            (DirectFilter::AsString, Some(PropertyConversion::One(ValueReading::Text))),
            (DirectFilter::AsNumber, Some(PropertyConversion::One(ValueReading::Float))),
            (DirectFilter::AsInteger, Some(PropertyConversion::One(ValueReading::Integer))),
            (DirectFilter::AsBoolean, Some(PropertyConversion::One(ValueReading::Boolean))),
            (DirectFilter::AsJson, Some(PropertyConversion::One(ValueReading::Json))),
            (DirectFilter::AsArray, Some(PropertyConversion::Array)),
            (DirectFilter::AsObject, Some(PropertyConversion::One(ValueReading::Object))),
            (
                DirectFilter::AsIri,
                Some(PropertyConversion::One(ValueReading::Identifier(IdentifierReading::Iri))),
            ),
            (
                DirectFilter::AsUrn,
                Some(PropertyConversion::One(ValueReading::Identifier(IdentifierReading::Urn))),
            ),
            (
                DirectFilter::AsGeometry,
                Some(PropertyConversion::One(ValueReading::Geometry(GeometryTarget::Preserve))),
            ),
        ] {
            assert_eq!(filter.reading(), reading, "{filter}");
        }
    }

    #[test]
    fn a_direct_filter_given_an_argument_fails_the_render() {
        for template in [
            "{{ value | as_integer(base=2) }}",
            "{{ value | tokens(sep=',') }}",
            "{{ value | ascii_id(keep='-') }}",
            "{{ value | uri_segment(keep='/') }}",
            "{{ value | percent_decode(plus=' ') }}",
        ] {
            let error = rendered(template, Value::from("7")).unwrap_err().to_string();
            assert!(error.contains("takes no arguments"), "{template}: {error}");
        }
    }

    #[test]
    fn only_as_string_keeps_empty_text() {
        for filter in DirectFilter::iter() {
            assert_eq!(filter.keeps_empty_text(), filter == DirectFilter::AsString, "{filter}");
        }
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
    fn uri_segment_runs_inside_a_template_tera_renders() {
        assert_eq!(
            render("{{ 'urn:ngsi-ld:Station:' ~ (value | uri_segment) }}", Value::from("A/17")),
            "urn:ngsi-ld:Station:A%2F17"
        );
        assert_eq!(render("{{ value | uri_segment }}", Value::from(7)), "7");
    }

    #[test]
    fn uri_segment_prints_nothing_for_a_null_or_empty_text_inside_tera() {
        assert_eq!(render("[{{ value | uri_segment }}]", Value::none()), "[]");
        assert_eq!(render("[{{ value | uri_segment }}]", Value::from("")), "[]");
    }

    #[test]
    fn uri_segment_fails_over_a_missing_field_inside_tera_naming_it_undefined() {
        let error = format!(
            "{:?}",
            rendered("{{ 'urn:ngsi-ld:Station:' ~ (absent | uri_segment) }}", Value::none()).unwrap_err()
        );

        assert!(error.contains("`uri_segment` was given `undefined`"), "{error}");
    }

    #[test]
    fn only_the_identifier_filters_and_percent_decode_fail_over_a_missing_field_inside_tera() {
        for filter in DirectFilter::iter() {
            assert_eq!(
                filter.fails_over_undefined(),
                matches!(
                    filter,
                    DirectFilter::AsciiId | DirectFilter::Tokens | DirectFilter::UriSegment | DirectFilter::PercentDecode
                ),
                "{filter}"
            );
        }
    }

    #[test]
    fn percent_decode_runs_inside_a_template_tera_renders() {
        assert_eq!(render("{{ value | percent_decode | upper }}", Value::from("Sensor%20%3CA%3E")), "SENSOR <A>");
    }

    #[test]
    fn percent_decode_prints_nothing_for_a_null_or_empty_text_inside_tera() {
        assert_eq!(render("[{{ value | percent_decode }}]", Value::none()), "[]");
        assert_eq!(render("[{{ value | percent_decode }}]", Value::from("")), "[]");
    }

    #[test]
    fn percent_decode_fails_over_a_missing_field_inside_tera_naming_it_undefined() {
        let error = format!("{:?}", rendered("{{ 'Device ' ~ (absent | percent_decode) }}", Value::none()).unwrap_err());

        assert!(error.contains("`percent_decode` was given `undefined`"), "{error}");
    }

    #[test]
    fn a_value_percent_decode_cannot_take_or_decode_fails_the_render_and_is_not_logged() {
        for (value, cause) in [
            (json!(5), "could not take the value it was given: a number is no text to percent-decode"),
            (
                json!("%FF"),
                "could not decode the value it was given: `%FF` decodes to bytes that are no UTF-8",
            ),
        ] {
            let (rendered, log) = during(|| rendered("{{ value | percent_decode }}", Value::try_from_serializable(&value).unwrap()));

            let error = format!("{:?}", rendered.unwrap_err());
            assert!(error.contains(&format!("`percent_decode` {cause}")), "{error}");
            assert_eq!(log.refusal, None, "{value}");
        }
    }

    #[test]
    fn ascii_id_and_tokens_fail_over_a_missing_field_inside_tera_naming_it_undefined() {
        for (template, filter) in [("{{ absent | ascii_id | lower }}", "ascii_id"), ("{{ absent | tokens | length }}", "tokens")] {
            let error = format!("{:?}", rendered(template, Value::none()).unwrap_err());

            assert!(error.contains(&format!("`{filter}` was given `undefined`")), "{template}: {error}");
        }
    }

    #[test]
    fn a_reading_filter_reads_a_missing_field_inside_tera_as_nothing() {
        assert_eq!(render("{% if absent | as_boolean %}open{% else %}closed{% endif %}", Value::none()), "closed");
        assert_eq!(render("[{{ absent | as_number }}]", Value::none()), "[]");
    }

    #[test]
    fn a_value_uri_segment_cannot_encode_fails_the_render_naming_its_shape_and_is_not_logged() {
        for (value, shape) in [(json!(true), "a boolean"), (json!(["a"]), "an array"), (json!({"a": 1}), "an object")] {
            let (rendered, log) = during(|| rendered("{{ value | uri_segment }}", Value::try_from_serializable(&value).unwrap()));

            let error = format!("{:?}", rendered.unwrap_err());
            assert!(
                error.contains(&format!(
                    "`uri_segment` could not take the value it was given: {shape} cannot be inserted into a URI"
                )),
                "{error}"
            );
            assert_eq!(log.refusal, None, "{value}");
        }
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

    #[test]
    fn a_reading_filter_gives_tera_the_value_it_read() {
        assert_eq!(render("{{ value | as_number + 1 }}", Value::from("21,5")), "22.5");
        assert_eq!(
            render("{% if value | as_boolean %}open{% else %}closed{% endif %}", Value::from("no")),
            "closed"
        );
        assert_eq!(render("{{ value | split(pat=',') | as_integer | join(sep='+') }}", Value::from("5,12")), "5+12");
    }

    #[test]
    fn a_value_a_reading_filter_refuses_fails_the_render_and_is_logged() {
        let (rendered, log) = during(|| rendered("{{ value | split(pat=',') | as_integer }}", Value::from("5,x")));

        let error = rendered.unwrap_err().to_string();
        assert!(
            error.contains("`as_integer` could not read the value it was given: `x` is not an integer"),
            "{error}"
        );
        assert_eq!(log.refusal, Some(ValueRefusal::unusable(RequiredValue::Integer, "x")));
    }

    #[test]
    fn the_nulls_a_reading_filter_leaves_out_inside_tera_are_logged() {
        let (rendered, log) = during(|| rendered("{{ value | as_string }}", Value::try_from_serializable(&json!([1, null, null])).unwrap()));

        assert_eq!(rendered.unwrap(), "[1]");
        assert_eq!(log.omitted.array_items, 2);
        assert_eq!(log.refusal, None);
    }
}
