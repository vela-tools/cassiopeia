//! A reading filter, such as `as_number`, reads the value it is given as the transformation it is
//! named after reads it: the same value, the same refusal, and the same nulls left out.
//!
//! Each filter reads each input of its transformation's tests that is not an array, through a plain
//! reference `{{ t | as_<reading> }}`, beside the transformation reading the same input as a
//! `Property`'s one part. The `json` and `object` readings keep every null they read, which only a
//! `Property` admitting the value leaves out, so they are compared with what the transformation
//! reads before admission; every other filter is compared with the value the `Property` holds.

use crate::attribute::conversion::fixtures::{applied_counting, member, property};
use cassiopeia_mapping::{
    reading::value_refusal::ValueRefusal,
    template::{
        TemplateSource,
        error::ResolutionFailure,
        input_reading::InputReading,
        runner::TemplateRunner,
        template_input::TemplateInput,
        template_namespaces::TemplateNamespaces,
    },
    template_location::TemplateLocation,
    template_site::TemplateSite,
    transformation::Transformation,
};
use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
use pretty_assertions::assert_eq;
use serde_json::{Value as JsonValue, json};
use smallvec::smallvec;
use std::{path::Path, sync::Arc};

/// What reading one value came to: the JSON it gave, null for nothing, or the refusal, with the
/// nulls it left out.
type Reading = (Result<JsonValue, ValueRefusal>, OmittedNulls);

/// What `{{ t | filter }}` resolves to over a record whose `t` is `value`.
fn through_filter(filter: &str, value: &JsonValue) -> Reading {
    let mut runner = TemplateRunner::new();
    let location = TemplateLocation::new(Arc::from(Path::new("gate.json5")), TemplateSite::EntityName);
    let compiled = runner
        .compile(&TemplateSource::new(format!("{{{{ t | {filter} }}}}")), &location, TemplateNamespaces::V4)
        .unwrap();
    let record = json!({ "t": value });
    let mut omitted = OmittedNulls::default();

    let resolved = runner
        .resolver()
        .resolve(&compiled, TemplateInput::new(&record, &InputReading::none()), &mut omitted)
        .map_err(|error| match *error.failure {
            ResolutionFailure::Unreadable { refusal, .. } => refusal,
            other @ (ResolutionFailure::Unfit { .. }
            | ResolutionFailure::NotUtf8 { .. }
            | ResolutionFailure::MissingField { .. }
            | ResolutionFailure::NullField { .. }
            | ResolutionFailure::Render { .. }
            | ResolutionFailure::Decode { .. }) => panic!("`{filter}` over {value} failed to resolve: {other}"),
        });
    (resolved, omitted)
}

/// The value a `Property` declaring `transformation` holds when its one part is `value`.
fn held(transformation: Transformation, value: &JsonValue) -> Reading {
    // The conversion consumes its part, and the filter reads the same value again.
    let (content, omitted) = applied_counting(smallvec![value.clone()], property(transformation));
    let held = content.map(|content| content.map_or(JsonValue::Null, |content| JsonValue::from(content.try_unwrap_value().unwrap())));
    (held, omitted)
}

/// What a `Property` declaring `transformation` reads from its one part `value`, before admitting
/// it.
fn read(transformation: Transformation, value: &JsonValue) -> Reading {
    // The conversion consumes its part, and the filter reads the same value again.
    let (read, omitted) = member(smallvec![value.clone()], property(transformation));
    (read.map(|read| read.unwrap_or(JsonValue::Null)), omitted)
}

/// Asserts that `filter` reads each of `inputs` as `transformation` does, compared through
/// `compared`.
fn assert_agrees(filter: &str, transformation: Transformation, compared: fn(Transformation, &JsonValue) -> Reading, inputs: &[JsonValue]) {
    for input in inputs {
        assert_eq!(through_filter(filter, input), compared(transformation, input), "`{filter}` over {input}");
    }
}

/// Inputs every reading treats as a field the record does not carry, or as the blank it is.
fn absent() -> [JsonValue; 3] {
    [JsonValue::Null, json!(""), json!("   ")]
}

#[test]
fn as_string_reads_as_the_string_transformation_does() {
    assert_agrees(
        "as_string",
        Transformation::String,
        held,
        &[
            json!("Station-42"),
            json!(42),
            json!(3.0),
            json!(1e16),
            json!(true),
            json!({"street": "Ring"}),
            json!({"a": null, "b": [1, null]}),
            json!(""),
            json!("   "),
            JsonValue::Null,
        ],
    );
}

#[test]
fn as_number_reads_as_the_float_transformation_does() {
    let mut inputs = vec![
        json!(25.5),
        json!("1,5"),
        json!("\t2,5 "),
        json!(r#""3,5""#),
        json!("NaN"),
        json!("x"),
        json!(true),
        json!({"n": 1.5}),
    ];
    inputs.extend(absent());

    assert_agrees("as_number", Transformation::Float, held, &inputs);
}

#[test]
fn as_integer_reads_as_the_integer_transformation_does() {
    let mut inputs = vec![
        json!("7"),
        json!("7.9"),
        json!("12"),
        json!(12.0),
        json!(" 12 "),
        json!("12,7"),
        json!(r#""12""#),
        json!("'12'"),
        json!(r#"" 12.7 ""#),
        json!("abc"),
        json!(" 12 apples "),
        json!(r#""abc""#),
        json!("99999999999999999999"),
        json!(false),
        json!({"n": 1}),
    ];
    inputs.extend(absent());

    assert_agrees("as_integer", Transformation::Integer, held, &inputs);
}

#[test]
fn as_boolean_reads_as_the_boolean_transformation_does() {
    let mut inputs = vec![
        json!("true"),
        json!("No"),
        json!("Yes"),
        json!("ON"),
        json!("0"),
        json!(1),
        json!(0.0),
        json!(false),
        json!("maybe"),
        json!({"open": true}),
    ];
    inputs.extend(absent());

    assert_agrees("as_boolean", Transformation::Boolean, held, &inputs);
}

#[test]
fn as_json_reads_as_the_json_transformation_does() {
    let mut inputs = vec![
        json!(r#"{"x":null}"#),
        json!(r#"{"a":1}"#),
        json!({"a": 1, "b": null}),
        json!("12.5"),
        json!("null"),
        json!("nope"),
        json!("{oops"),
        json!(7),
    ];
    inputs.extend(absent());

    assert_agrees("as_json", Transformation::Json, read, &inputs);
}

#[test]
fn as_array_reads_as_the_array_transformation_does() {
    let mut inputs = vec![
        json!("[1,null]"),
        json!(r#"["  ",null,7]"#),
        json!("[null]"),
        json!("BS IN"),
        json!(7),
        json!({"street": "Ring"}),
    ];
    inputs.extend(absent());

    assert_agrees("as_array", Transformation::Array, held, &inputs);
}

#[test]
fn as_object_reads_as_the_object_transformation_does() {
    let mut inputs = vec![
        json!({"a": 1, "b": null}),
        json!(r#"{"a":null}"#),
        json!({}),
        json!("nope"),
        json!("null"),
        json!("[1]"),
        json!(7),
    ];
    inputs.extend(absent());

    assert_agrees("as_object", Transformation::Object, read, &inputs);
}

#[test]
fn as_iri_reads_as_the_iri_transformation_does() {
    let mut inputs = vec![
        json!("  HTTP://Example.org/a "),
        json!("http://User@Example.org/"),
        json!("http://example.org/%7efoo%2f"),
        json!("http://example.org:80/a"),
        json!("mailto:A@B.org"),
        json!("not an iri"),
        json!("/a/b"),
        json!(12),
    ];
    inputs.extend(absent());

    assert_agrees("as_iri", Transformation::Iri, held, &inputs);
}

#[test]
fn as_urn_reads_as_the_urn_transformation_does() {
    let mut inputs = vec![
        json!("URN:NGSI-LD:Building:B-12"),
        json!("urn:ex:%7e"),
        json!(" urn:ngsi-ld:vocab:electricMicrobus "),
        json!("B-12"),
        json!("http://example.org"),
    ];
    inputs.extend(absent());

    assert_agrees("as_urn", Transformation::Urn, held, &inputs);
}

#[test]
fn as_geometry_reads_as_the_geometry_transformation_does() {
    let mut inputs = vec![
        json!({"type": "Point", "coordinates": [9.17, 45.47]}),
        json!(r#"{"type":"LineString","coordinates":[[0,0],[1,1]]}"#),
        json!({"type": "GeometryCollection", "geometries": [{"type": "Point", "coordinates": [1.0, 2.0]}]}),
        json!({"type": "Point", "coordinates": [16.37, 91.0]}),
        json!({"type": "Polygon", "coordinates": [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.5, 0.5]]]}),
        json!("not a geometry"),
        json!({"street": "Ring"}),
    ];
    inputs.extend(absent());

    assert_agrees("as_geometry", Transformation::Geometry, held, &inputs);
}
