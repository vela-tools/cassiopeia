pub mod ascii_id;
pub mod cefact_unit;
pub mod clean;
pub mod date_shift;
pub mod date_subtract_seconds;
pub mod direct_filter;
pub mod elementary;
pub mod filter_failure;
pub mod get;
pub mod json_decode;
pub mod language_map;
pub mod not_utf8;
pub mod percent_decode;
pub(crate) mod reading;
#[cfg(test)]
mod resolution_fixture;
pub mod rounding;
pub mod time_filter;
pub mod tokens;
pub mod trigonometry;
pub mod unfit_value;
pub mod uri_segment;
pub mod written_language;

use crate::template::{
    filter::{
        clean::clean,
        date_shift::{DATE_SHIFT, date_shift},
        get::get,
    },
    registrar::Registrar,
};
use tera::{Kwargs, State, Value};

/// Registers every Cassiopeia-defined filter on a Tera engine.
///
/// Kept in one place so a newly added filter is available to every engine the crate builds,
/// rather than only to whichever construction path happened to be updated.
pub fn register(registrar: &mut Registrar) {
    registrar.filter("clean", clean);
    registrar.filter("get", get);
    registrar.filter(DATE_SHIFT, |value: &Value, kwargs: Kwargs, _state: &State| date_shift(value, &kwargs));
    cefact_unit::register(registrar);
    date_subtract_seconds::register(registrar);
    direct_filter::register(registrar);
    elementary::register(registrar);
    json_decode::register(registrar);
    language_map::register(registrar);
    rounding::register(registrar);
    time_filter::register(registrar);
    trigonometry::register(registrar);
}

#[cfg(test)]
mod tests {
    use crate::template::{filter::register, registrar::Registrar};
    use pretty_assertions::assert_eq;
    use tera::Context;

    fn render(template: &str) -> String {
        let mut registrar = Registrar::with_engine_builtins();
        register(&mut registrar);
        let (mut tera, _) = registrar.finish();
        tera.add_raw_template("t", template).unwrap();

        tera.render("t", &Context::new()).unwrap()
    }

    #[test]
    fn the_cefact_unit_filter_is_registered() {
        assert_eq!(render(r#"{{ "ug/m3" | cefact_unit }}"#), "GQ");
    }

    #[test]
    fn the_clean_filter_is_registered() {
        assert_eq!(render(r#"{{ "Main   Street " | clean }}"#), "Main Street");
    }

    #[test]
    fn the_ascii_id_tokens_and_uri_segment_filters_are_registered() {
        assert_eq!(render(r#"{{ "E 7/W" | ascii_id }}"#), "E7W");
        assert_eq!(render(r#"{{ "744 777, 320" | tokens | last }}"#), "320");
        assert_eq!(render(r#"{{ "A/17" | uri_segment }}"#), "A%2F17");
    }

    #[test]
    fn the_percent_decode_filter_is_registered() {
        assert_eq!(render(r#"{{ "a%20b" | percent_decode }}"#), "a b");
    }

    #[test]
    fn the_reading_filters_are_registered() {
        assert_eq!(
            render(r#"{{ "21,5" | as_number }} {{ "7.9" | as_integer }} {{ "Yes" | as_boolean }} {{ 5 | as_string }}"#),
            "21.5 7 true 5"
        );
        assert_eq!(
            render(r#"{{ '{"a":1}' | as_json | get(key="a") }} {{ '{"a":2}' | as_object | get(key="a") }}"#),
            "1 2"
        );
        assert_eq!(
            render(r#"{{ "[1,2]" | as_array | length }} {{ "URN:Ex:a" | as_urn }} {{ "HTTP://A.org" | as_iri }}"#),
            "2 urn:ex:a http://a.org/"
        );
        assert_eq!(
            render(r#"{{ '{"type":"Point","coordinates":[1,2]}' | as_geometry | get(key="type") }}"#),
            "Point"
        );
    }

    #[test]
    fn the_time_filters_are_registered() {
        assert_eq!(
            render(
                r#"{{ "06.11.2026, 22:30" | as_datetime(format="%d.%m.%Y, %H:%M", timezone="Europe/Vienna") }} {{ "06/11/2026" | as_date }} {{ "2026-11-06 22:30" | as_time }}"#
            ),
            "2026-11-06T21:30:00Z 2026-11-06 22:30:00Z"
        );
    }

    #[test]
    fn the_date_subtract_seconds_filter_is_registered() {
        assert_eq!(
            render(r#"{{ "2026-04-03T22:00:20Z" | date_subtract_seconds(seconds=20) }}"#),
            "2026-04-03T22:00:00Z"
        );
    }

    #[test]
    fn the_date_shift_filter_is_registered() {
        assert_eq!(render(r#"{{ "2026-04-03T22:00:20Z" | date_shift(seconds=-20) }}"#), "2026-04-03T22:00:00Z");
    }

    #[test]
    fn the_elementary_filters_are_registered() {
        assert_eq!(render("{{ 16 | sqrt }}"), "4.0");
    }

    #[test]
    fn the_language_map_filter_is_registered() {
        assert_eq!(render(r#"{% set map = "Center" | language_map(language='en') %}{{ map.en }}"#), "Center");
    }

    #[test]
    fn the_json_decode_filter_is_registered() {
        assert_eq!(render(r#"{{ '[{"id": 7}]' | json_decode | first | get(key="id") }}"#), "7");
    }

    #[test]
    fn the_rounding_filters_are_registered() {
        assert_eq!(render("{{ 2.9 | floor }}"), "2.0");
    }

    #[test]
    fn the_trigonometry_filters_are_registered() {
        assert_eq!(render("{{ 0 | cos }}"), "1.0");
    }
}
