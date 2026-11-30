use crate::attribute::{conversion::value_conversion::ValueConversion, resolution_context::ResolutionContext, resolution_error::Result};
use cassiopeia_mapping::document::{
    coordinate_reading::CoordinateReading,
    member_name::MemberName,
    structured_value::StructuredValue,
    template_form::Compiled,
};
use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
use indexmap::IndexMap;
use serde_json::{Map, Value as JsonValue};

/// How the type of the declaration holding a structured value takes a member or item that resolves
/// to nothing, or to something empty.
///
/// Every type leaves out a member or item that resolves to nothing, a field the record lacks; the
/// types differ on what else gives nothing, and on what nothing costs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StructureRule {
    /// A value, as a `Property` or a `ListProperty` holds: empty text is a value, as it is when the
    /// value is read whole, while a `null` and an empty object or array are nothing, as a whole
    /// value that is one carries none.
    Value,
    /// A JSON payload, which NGSI-LD never interprets (ETSI GS CIM 009 v1.9.1 clause 4.5.24.2): a
    /// `null`, empty text and an empty object or array are kept as built.
    Payload,
    /// Text read into something else, such as a `languageMap` entry or a qualifier: a `null` and
    /// empty text are nothing, as blank text read as anything but text carries none, and so is an
    /// empty object or array.
    Text,
    /// A `GeoJSON` geometry template, whose positions are never partial (RFC 7946 clause 3.1.1): what
    /// gives nothing under [`StructureRule::Text`] gives no geometry at all, so a missing coordinate is
    /// no geometry rather than a position at the wrong place.
    Geometry,
}

impl StructureRule {
    /// The rule of the type a value read under `conversion` is held by.
    pub(crate) const fn of(conversion: ValueConversion) -> StructureRule {
        match conversion {
            ValueConversion::GeoProperty(_, _, CoordinateReading::FromText) => StructureRule::Geometry,
            ValueConversion::Property(..) | ValueConversion::ListProperty(..) => StructureRule::Value,
            ValueConversion::JsonProperty(_) => StructureRule::Payload,
            ValueConversion::GeoProperty(_, _, CoordinateReading::V4)
            | ValueConversion::LanguageMap(_)
            | ValueConversion::LanguageText
            | ValueConversion::VocabProperty(_) => StructureRule::Text,
        }
    }

    /// What a member or item that gave `value` contributes to the structure: `value` itself, or
    /// `None` when it gives nothing.
    fn admit(self, value: JsonValue) -> Option<JsonValue> {
        let gives = match &value {
            JsonValue::Null => self.keeps_payload(),
            JsonValue::Bool(_) | JsonValue::Number(_) => true,
            JsonValue::String(text) => !text.is_empty() || self.keeps_empty_text(),
            JsonValue::Array(items) => !items.is_empty() || self.keeps_payload(),
            JsonValue::Object(members) => !members.is_empty() || self.keeps_payload(),
        };
        gives.then_some(value)
    }

    /// Whether empty text is a value under the rule.
    const fn keeps_empty_text(self) -> bool {
        match self {
            StructureRule::Value | StructureRule::Payload => true,
            StructureRule::Text | StructureRule::Geometry => false,
        }
    }

    /// Whether a `null` and an empty object or array are kept as built, as only a payload no reader
    /// interprets keeps them.
    const fn keeps_payload(self) -> bool {
        match self {
            StructureRule::Payload => true,
            StructureRule::Value | StructureRule::Text | StructureRule::Geometry => false,
        }
    }

    /// Whether a member or item that gives nothing leaves the whole structure nothing.
    const fn needs_every_part(self) -> bool {
        match self {
            StructureRule::Geometry => true,
            StructureRule::Value | StructureRule::Payload | StructureRule::Text => false,
        }
    }
}

/// The raw JSON object a structured value declaration's `members` build for the record, or `None`
/// when they build nothing.
///
/// Each member is built as [`built_part`] builds it. A member that gives nothing is left out, or
/// under [`StructureRule::Geometry`] leaves the whole structure nothing, and an object left with no
/// member is nothing; an object declared with no member is the literal empty object it is written
/// as, taken as `rule` takes it.
///
/// # Errors
/// Returns [`ResolutionError::Template`](crate::attribute::resolution_error::ResolutionError::Template)
/// when a template fails to render.
pub(crate) fn built_object(
    ctx: &ResolutionContext,
    members: &IndexMap<MemberName, StructuredValue<Compiled>>,
    omitted: &mut OmittedNulls,
    rule: StructureRule,
) -> Result<Option<JsonValue>> {
    if members.is_empty() {
        return Ok(rule.admit(JsonValue::Object(Map::new())));
    }
    let mut object = Map::new();
    for (member, value) in members {
        match built_part(ctx, value, omitted, rule)? {
            Some(built) => {
                object.insert(member.as_str().to_owned(), built);
            }
            None if rule.needs_every_part() => return Ok(None),
            None => {}
        }
    }
    Ok((!object.is_empty()).then_some(JsonValue::Object(object)))
}

/// The raw JSON array a structured value declaration's `items` build for the record, or `None` when
/// they build nothing, by the rules [`built_object`] builds an object by.
///
/// # Errors
/// Returns [`ResolutionError::Template`](crate::attribute::resolution_error::ResolutionError::Template)
/// when a template fails to render.
pub(crate) fn built_array(
    ctx: &ResolutionContext,
    items: &[StructuredValue<Compiled>],
    omitted: &mut OmittedNulls,
    rule: StructureRule,
) -> Result<Option<JsonValue>> {
    if items.is_empty() {
        return Ok(rule.admit(JsonValue::Array(Vec::new())));
    }
    let mut built_items = Vec::with_capacity(items.len());
    for item in items {
        match built_part(ctx, item, omitted, rule)? {
            Some(built) => built_items.push(built),
            None if rule.needs_every_part() => return Ok(None),
            None => {}
        }
    }
    Ok((!built_items.is_empty()).then_some(JsonValue::Array(built_items)))
}

/// What one member or item builds: a template the value it holds, nothing when it holds none (see
/// [`resolve_held`](cassiopeia_mapping::template::resolver::TemplateResolver::resolve_held)), a
/// literal itself, each taken as `rule` takes it, and an
/// object or array what its own members or items build. A null nested in what a template gives is
/// kept, for the type of the declaration holding the structure to admit as its clause says.
///
/// # Errors
/// Returns [`ResolutionError::Template`](crate::attribute::resolution_error::ResolutionError::Template)
/// when a template fails to render.
fn built_part(ctx: &ResolutionContext, value: &StructuredValue<Compiled>, omitted: &mut OmittedNulls, rule: StructureRule) -> Result<Option<JsonValue>> {
    match value {
        StructuredValue::Template(template) => Ok(ctx.resolver.resolve_held(template, ctx.input, omitted)?.and_then(|held| rule.admit(held))),
        // The structure owns its literal, which every record of the mapping reads.
        StructuredValue::Literal(literal) => Ok(rule.admit(literal.clone())),
        StructuredValue::Object(members) => built_object(ctx, members, omitted, rule),
        StructuredValue::Array(items) => built_array(ctx, items, omitted, rule),
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute::{
        declared_value::DeclaredValue,
        resolution_fixture::Resolution,
        structured_value::{StructureRule, built_array, built_object},
    };
    use cassiopeia_mapping::document::{structured_value::StructuredValue, value_declaration::ValueDeclaration};
    use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    /// What the value of the mapping format v5 attribute `attribute` builds for `record` under
    /// `rule`, or under the rule of the attribute's own type when `rule` is `None`.
    fn built_under(attribute: &str, record: JsonValue, rule: Option<StructureRule>) -> Option<JsonValue> {
        let resolution = Resolution::v5(attribute, record);
        let DeclaredValue::Read { value, conversion } = resolution.declared() else {
            panic!("expected a value read whole");
        };
        let rule = rule.unwrap_or(StructureRule::of(conversion));
        let mut omitted = OmittedNulls::default();
        match value {
            ValueDeclaration::Structured(StructuredValue::Object(members)) => built_object(&resolution.context(), members, &mut omitted, rule).unwrap(),
            ValueDeclaration::Structured(StructuredValue::Array(items)) => built_array(&resolution.context(), items, &mut omitted, rule).unwrap(),
            other @ (ValueDeclaration::Structured(StructuredValue::Template(_) | StructuredValue::Literal(_))
            | ValueDeclaration::Parts(_)
            | ValueDeclaration::Members(_)) => {
                panic!("expected a structure, got {other:?}")
            }
        }
    }

    /// What the value of the mapping format v5 attribute `attribute` builds for `record`, by the rule
    /// of its own type.
    fn built(attribute: &str, record: JsonValue) -> Option<JsonValue> {
        built_under(attribute, record, None)
    }

    #[test]
    fn a_missing_part_of_a_geometry_template_leaves_the_whole_structure_nothing() {
        let point = r#"{ type: "GeoProperty", value: { type: "Point", coordinates: ["{{ lon }}", "{{ lat }}", "{{ alt }}"] } }"#;

        assert_eq!(built(point, json!({ "lat": "48.2", "alt": "200" })), None);
        assert_eq!(built(point, json!({ "lon": "", "lat": "48.2", "alt": "200" })), None);
    }

    #[test]
    fn an_object_keeps_the_members_that_build_something_each_with_its_json_type() {
        assert_eq!(
            built(r#"{ value: { a: "{{ x }}", b: "{{ y }}", c: 2, d: { e: "{{ z }}" } } }"#, json!({ "x": 7 })),
            Some(json!({ "a": 7, "c": 2 }))
        );
    }

    #[test]
    fn an_array_keeps_the_items_that_build_something_in_order() {
        assert_eq!(built(r#"{ value: ["{{ a }}", "{{ b }}", 3] }"#, json!({ "a": "x" })), Some(json!(["x", 3])));
    }

    #[test]
    fn a_structure_that_builds_nothing_is_nothing() {
        assert_eq!(built(r#"{ value: { a: "{{ x }}", b: ["{{ y }}"] } }"#, json!({})), None);
    }

    #[test]
    fn a_null_nested_in_what_a_template_gives_is_kept_for_the_type_to_admit() {
        assert_eq!(
            built(r#"{ value: { a: "{{ o }}" } }"#, json!({ "o": { "p": null, "q": 1 } })),
            Some(json!({ "a": { "p": null, "q": 1 } }))
        );
    }

    #[test]
    fn a_value_s_members_and_items_keep_empty_text_as_the_value_read_whole_does() {
        assert_eq!(
            built(r#"{ value: { a: "{{ x }}", b: "", c: ["{{ x }}", "y"] } }"#, json!({ "x": "" })),
            Some(json!({ "a": "", "b": "", "c": ["", "y"] }))
        );
    }

    #[test]
    fn a_value_leaves_out_an_empty_object_or_array_a_member_gives_as_the_value_read_whole_does() {
        assert_eq!(
            built(r#"{ value: { a: "{{ o }}", b: "{{ l }}", c: 1 } }"#, json!({ "o": {}, "l": [] })),
            Some(json!({ "c": 1 }))
        );
    }

    #[test]
    fn a_json_payload_keeps_empty_text_and_empty_objects_and_arrays_as_built() {
        assert_eq!(
            built(
                r#"{ type: "JsonProperty", json: { a: {}, b: [], c: "", d: "{{ x }}", e: "{{ o }}", f: "{{ missing }}" } }"#,
                json!({ "x": "", "o": {} })
            ),
            Some(json!({ "a": {}, "b": [], "c": "", "d": "", "e": {} }))
        );
    }

    #[test]
    fn a_json_payload_keeps_a_null_a_member_or_item_reads_and_leaves_out_one_whose_field_is_missing() {
        assert_eq!(
            built(
                r#"{ type: "JsonProperty", json: { a: "{{ x }}", b: "{{ missing }}", c: ["{{ x }}", "{{ missing }}", 1] } }"#,
                json!({ "x": null })
            ),
            Some(json!({ "a": null, "c": [null, 1] }))
        );
    }

    #[test]
    fn a_json_payload_leaves_out_a_member_or_item_whose_composite_or_tera_template_gives_nothing() {
        let payload = r#"{ type: "JsonProperty", json: { a: "x-{{ m }}", b: 1, c: ["{% if m %}{{ m | upper }}{% endif %}", 2] } }"#;

        assert_eq!(built(payload, json!({})), Some(json!({ "b": 1, "c": [2] })));
        assert_eq!(built(payload, json!({ "m": null })), Some(json!({ "b": 1, "c": [2] })));
        assert_eq!(built(payload, json!({ "m": "q" })), Some(json!({ "a": "x-q", "b": 1, "c": ["Q", 2] })));
    }

    #[test]
    fn a_value_leaves_out_a_null_a_member_reads_as_it_leaves_out_a_missing_one() {
        assert_eq!(
            built(r#"{ value: { a: "{{ x }}", b: "{{ missing }}", c: 1 } }"#, json!({ "x": null })),
            Some(json!({ "c": 1 }))
        );
    }

    #[test]
    fn text_read_into_something_else_leaves_out_empty_text() {
        assert_eq!(
            built_under(r#"{ value: ["{{ a }}", "{{ b }}"] }"#, json!({ "a": "", "b": "x" }), Some(StructureRule::Text)),
            Some(json!(["x"]))
        );
    }
}
