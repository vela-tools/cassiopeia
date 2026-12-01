//! The `date` filter and the `before` and `after` tests of Tera's contributed set, resolved as the
//! value of a format v5 `Property` with no `as`: the text `date` writes for each time spelling it
//! reads, with an offset, without one, or as POSIX seconds, the instants `before` and `after`
//! compare, and the values both refuse.

use crate::attribute::{
    resolution_error::ResolutionError,
    resolution_fixture::{v5_property_failure, v5_property_value},
};
use pretty_assertions::assert_eq;
use serde_json::{Value as JsonValue, json};
use std::{error::Error, iter};

/// `date` writing an instant in UTC with a literal `Z`.
const UTC_STAMP: &str = "{{ t | date(format='%Y-%m-%dT%H:%M:%SZ', timezone='UTC') }}";

/// `date` with its default pattern.
const DEFAULT_DATE: &str = "{{ t | date }}";

/// Every message of the chain `failure` is reported with, outermost first, as `-v` prints it.
fn reason(failure: &ResolutionError) -> String {
    iter::successors(Some(failure as &dyn Error), |&error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<String>>()
        .join(": ")
}

/// Checks that `template` fails to render over `record`, the failure a template's own, and returns
/// what `-v` reports of it.
fn failed(template: &str, record: JsonValue) -> String {
    let failure = v5_property_failure(template, record);
    assert!(matches!(failure, ResolutionError::Template { .. }), "{template}: {failure:?}");
    reason(&failure)
}

#[test]
fn an_epoch_in_seconds_is_written_as_the_utc_instant_it_names() {
    assert_eq!(v5_property_value(UTC_STAMP, json!({ "t": 1_795_687_200 })), Some(json!("2026-11-26T10:00:00Z")));
}

#[test]
fn a_time_with_an_offset_or_a_zone_is_written_as_the_same_utc_instant() {
    for t in [
        "2026-11-26T11:00:00+01:00",
        "2026-11-26T10:00:00Z",
        "2026-11-26T11:00:00+01:00[Europe/Ljubljana]",
    ] {
        assert_eq!(v5_property_value(UTC_STAMP, json!({ "t": t })), Some(json!("2026-11-26T10:00:00Z")), "{t}");
    }
}

#[test]
fn a_pattern_without_a_fraction_drops_the_fraction_of_a_second() {
    assert_eq!(
        v5_property_value(UTC_STAMP, json!({ "t": "2019-07-04T13:33:03.969Z" })),
        Some(json!("2019-07-04T13:33:03Z"))
    );
}

#[test]
fn the_default_pattern_writes_the_date() {
    assert_eq!(v5_property_value(DEFAULT_DATE, json!({ "t": 1_795_687_200 })), Some(json!("2026-11-26")));
}

#[test]
fn without_a_timezone_a_time_with_an_offset_keeps_it() {
    assert_eq!(
        v5_property_value("{{ t | date(format='%Y-%m-%d %H:%M %z') }}", json!({ "t": "2026-11-26T11:00:00+01:00" })),
        Some(json!("2026-11-26 11:00 +0100"))
    );
}

#[test]
fn a_named_timezone_converts_an_instant_into_its_local_time_summer_time_included() {
    const LOCAL: &str = "{{ t | date(format='%Y-%m-%d %H:%M', timezone='Europe/Ljubljana') }}";

    assert_eq!(
        v5_property_value(LOCAL, json!({ "t": "2026-11-26T10:00:00Z" })),
        Some(json!("2026-11-26 11:00"))
    );
    assert_eq!(
        v5_property_value(LOCAL, json!({ "t": "2026-07-01T10:00:00Z" })),
        Some(json!("2026-07-01 12:00"))
    );
}

#[test]
fn a_time_or_a_date_without_an_offset_is_read_in_utc_when_no_timezone_is_named() {
    const STAMP: &str = "{{ t | date(format='%Y-%m-%dT%H:%M:%SZ') }}";

    assert_eq!(
        v5_property_value(STAMP, json!({ "t": "2026-11-26T10:00:00" })),
        Some(json!("2026-11-26T10:00:00Z"))
    );
    assert_eq!(v5_property_value(STAMP, json!({ "t": "2026-11-26" })), Some(json!("2026-11-26T00:00:00Z")));
}

#[test]
fn a_time_without_an_offset_is_read_in_the_named_timezone_not_converted_into_it() {
    assert_eq!(
        v5_property_value(
            "{{ t | date(format='%H:%M', timezone='Europe/Ljubljana') }}",
            json!({ "t": "2026-11-26T10:00:00" })
        ),
        Some(json!("10:00"))
    );
}

#[test]
fn the_text_of_an_epoch_is_read_as_one_through_as_integer() {
    assert_eq!(
        v5_property_value(
            "{{ t | as_integer | date(format='%Y-%m-%dT%H:%M:%SZ', timezone='UTC') }}",
            json!({ "t": "1795687200" })
        ),
        Some(json!("2026-11-26T10:00:00Z"))
    );
}

#[test]
fn text_that_date_cannot_read_fails_the_template_quoting_the_text() {
    for text in ["1795687200", "yesterday", "26.11.2026"] {
        let reason = failed(DEFAULT_DATE, json!({ "t": text }));
        assert!(reason.contains(&format!("The string {text} cannot be parsed as a valid date")), "{reason}");
    }
}

#[test]
fn an_epoch_in_milliseconds_a_fractional_epoch_a_null_and_a_missing_field_fail_the_template() {
    for record in [
        json!({ "t": 1_795_687_200_000_i64 }),
        json!({ "t": 1_795_687_200.5 }),
        json!({ "t": null }),
        json!({ "other": 1 }),
    ] {
        failed(DEFAULT_DATE, record);
    }
}

#[test]
fn an_unknown_timezone_or_a_malformed_pattern_fails_the_template() {
    for template in ["{{ t | date(timezone='Narnia') }}", "{{ t | date(format='%1') }}"] {
        failed(template, json!({ "t": 1_795_687_200 }));
    }
}

#[test]
fn a_guard_on_a_missing_field_gives_no_value() {
    assert_eq!(v5_property_value("{% if t %}{{ t | date }}{% endif %}", json!({ "other": 1 })), None);
}

#[test]
fn a_locale_writes_localized_words_from_a_uts_35_pattern_and_needs_one() {
    assert_eq!(
        v5_property_value("{{ t | date(format='d MMMM y', locale='fr') }}", json!({ "t": "2026-08-24" })),
        Some(json!("24 août 2026"))
    );
    for template in ["{{ t | date(locale='fr') }}", "{{ t | date(format='%Y', locale='fr') }}"] {
        failed(template, json!({ "t": "2026-08-24" }));
    }
}

/// The record of two instants half an hour apart, `a` at 10:00:00Z written with an offset of
/// `+01:00` and `b` at 10:30:00Z.
fn half_an_hour_apart() -> JsonValue {
    json!({ "a": "2026-11-26T11:00:00+01:00", "b": "2026-11-26T10:30:00Z" })
}

#[test]
fn before_and_after_compare_instants_whatever_offset_each_is_written_with() {
    assert_eq!(
        v5_property_value("{% if a is before(other=b) %}a{% else %}b{% endif %}", half_an_hour_apart()),
        Some(json!("a"))
    );
    assert_eq!(
        v5_property_value("{% if a is after(other=b) %}a{% else %}b{% endif %}", half_an_hour_apart()),
        Some(json!("b"))
    );
}

#[test]
fn a_test_as_the_whole_expression_gives_a_boolean() {
    assert_eq!(v5_property_value("{{ a is before(other=b) }}", half_an_hour_apart()), Some(json!(true)));
}

/// What `{% if a is <test> %}yes{% else %}no{% endif %}` gives over `a` and `b`.
fn compared(test: &str, a: &JsonValue, b: &JsonValue) -> Option<JsonValue> {
    v5_property_value(&format!("{{% if a is {test} %}}yes{{% else %}}no{{% endif %}}"), json!({ "a": a, "b": b }))
}

#[test]
fn the_same_instant_is_neither_before_nor_after_unless_inclusive() {
    let (a, b) = (json!("2026-11-26T11:00:00+01:00"), json!("2026-11-26T10:00:00Z"));

    for test in ["before(other=b)", "after(other=b)"] {
        assert_eq!(compared(test, &a, &b), Some(json!("no")), "{test}");
    }
    for test in ["before(other=b, inclusive=true)", "after(other=b, inclusive=true)"] {
        assert_eq!(compared(test, &a, &b), Some(json!("yes")), "{test}");
    }
}

#[test]
fn an_epoch_and_a_text_are_compared_as_instants() {
    assert_eq!(
        compared("before(other=b)", &json!(1_795_687_200), &json!("2026-11-26T10:30:00Z")),
        Some(json!("yes"))
    );
}

#[test]
fn a_time_without_an_offset_is_compared_as_utc() {
    let (a, b) = (json!("2026-11-26T10:00:00"), json!("2026-11-26T10:00:00Z"));

    assert_eq!(compared("before(other=b)", &a, &b), Some(json!("no")));
    assert_eq!(compared("before(other=b, inclusive=true)", &a, &b), Some(json!("yes")));
}

#[test]
fn a_test_over_a_missing_field_fails_unless_guarded() {
    const GUARDED: &str = "{% if a and a is before(other=b) %}yes{% else %}no{% endif %}";

    failed(
        "{% if a is before(other=b) %}yes{% else %}no{% endif %}",
        json!({ "b": "2026-11-26T10:30:00Z" }),
    );
    assert_eq!(v5_property_value(GUARDED, json!({ "b": "2026-11-26T10:30:00Z" })), Some(json!("no")));
    failed(GUARDED, json!({ "a": "1795687200", "b": "2026-11-26T10:30:00Z" }));
}
