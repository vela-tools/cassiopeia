use crate::attribute::{conversion::value_conversion::ValueConversion, resolution_context::ResolutionContext, resolution_error::Result};
use cassiopeia_mapping::{
    document::{coordinate_reading::CoordinateReading, template_form::Compiled, value_declaration::ValueDeclaration},
    template::CompiledTemplate,
};
use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
use serde_json::{Map, Value as JsonValue};

/// What a member or item of a structured value that builds nothing costs the structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MissingPart {
    /// Only itself: it is left out, and the rest of the structure is built.
    LeftOut,
    /// The whole structure, which builds nothing: a `GeoJSON` geometry template, whose positions are
    /// never partial (RFC 7946 clause 3.1.1), so a missing coordinate is no geometry rather than a
    /// position at the wrong place.
    Absent,
}

impl MissingPart {
    /// What a missing part costs a value read under `conversion`: the whole geometry a `GeoJSON`
    /// geometry template builds, and only itself in every other value.
    pub(crate) const fn of(conversion: ValueConversion) -> MissingPart {
        match conversion {
            ValueConversion::GeoProperty(_, _, CoordinateReading::FromText) => MissingPart::Absent,
            ValueConversion::GeoProperty(_, _, CoordinateReading::V4)
            | ValueConversion::Property(..)
            | ValueConversion::ListProperty(..)
            | ValueConversion::JsonProperty(_)
            | ValueConversion::LanguageMap(_)
            | ValueConversion::LanguageText
            | ValueConversion::VocabProperty(_) => MissingPart::LeftOut,
        }
    }
}

/// The raw JSON a structured value declaration builds for the record, or `None` when it builds
/// nothing.
///
/// A template gives the value it resolves to and a literal itself; an object gives its members and
/// an array its items, each built the same way. A member or an item that builds nothing, or resolves
/// to null or empty text, costs what `missing` says, and an object or array left with nothing is
/// nothing. A null nested in what a template gives is kept, for the type of the declaration holding
/// the structure to admit as its clause says.
///
/// # Errors
/// Returns [`ResolutionError::Template`](crate::attribute::resolution_error::ResolutionError::Template)
/// when a template fails to render.
pub(crate) fn structured(
    ctx: &ResolutionContext,
    value: &ValueDeclaration<Compiled>,
    omitted: &mut OmittedNulls,
    missing: MissingPart,
) -> Result<Option<JsonValue>> {
    let built = match value {
        ValueDeclaration::Template(template) => resolved(ctx, template, omitted)?,
        // The structure owns its literal, which every record of the mapping reads.
        ValueDeclaration::Literal(literal) => literal.clone(),
        ValueDeclaration::Object(members) => {
            let mut object = Map::new();
            for (member, value) in members {
                match (structured(ctx, value, omitted, missing)?, missing) {
                    (Some(built), MissingPart::LeftOut | MissingPart::Absent) => {
                        object.insert(member.as_str().to_owned(), built);
                    }
                    (None, MissingPart::LeftOut) => {}
                    (None, MissingPart::Absent) => return Ok(None),
                }
            }
            JsonValue::Object(object)
        }
        ValueDeclaration::Array(items) => {
            let mut built_items = Vec::with_capacity(items.len());
            for item in items {
                match (structured(ctx, item, omitted, missing)?, missing) {
                    (Some(built), MissingPart::LeftOut | MissingPart::Absent) => built_items.push(built),
                    (None, MissingPart::LeftOut) => {}
                    (None, MissingPart::Absent) => return Ok(None),
                }
            }
            JsonValue::Array(built_items)
        }
        // Parts and members are how a mapping format v4 document declares a value, never nested in
        // a structure.
        ValueDeclaration::Parts(_) | ValueDeclaration::Members(_) => JsonValue::Null,
    };
    Ok(match &built {
        JsonValue::Null => None,
        JsonValue::String(text) if text.is_empty() => None,
        JsonValue::Array(items) if items.is_empty() => None,
        JsonValue::Object(members) if members.is_empty() => None,
        JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Array(_) | JsonValue::Object(_) => Some(built),
    })
}

/// What `template` resolves to for the record.
fn resolved(ctx: &ResolutionContext, template: &CompiledTemplate, omitted: &mut OmittedNulls) -> Result<JsonValue> {
    Ok(ctx.resolver.resolve(template, ctx.input, omitted)?)
}

#[cfg(test)]
mod tests {
    use crate::attribute::{
        resolution_fixture::Resolution,
        structured_value::{MissingPart, structured},
    };
    use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    /// What the `value` of the mapping format v5 Property `attribute` builds for `record`.
    fn built(attribute: &str, record: JsonValue) -> Option<JsonValue> {
        let resolution = Resolution::v5(attribute, record);
        structured(&resolution.context(), resolution.value(), &mut OmittedNulls::default(), MissingPart::LeftOut).unwrap()
    }

    #[test]
    fn a_missing_part_of_a_geometry_template_leaves_the_whole_structure_nothing() {
        let resolution = Resolution::v5(
            r#"{ type: "GeoProperty", value: { type: "Point", coordinates: ["{{ lon }}", "{{ lat }}", "{{ alt }}"] } }"#,
            json!({ "lat": "48.2", "alt": "200" }),
        );
        let built = structured(&resolution.context(), resolution.value(), &mut OmittedNulls::default(), MissingPart::Absent).unwrap();

        assert_eq!(built, None);
    }

    #[test]
    fn an_object_keeps_the_members_that_build_something_each_with_its_json_type() {
        assert_eq!(
            built(
                r#"{ value: { a: "{{ x }}", b: "{{ y }}", c: 2, d: { e: "{{ z }}" } } }"#,
                json!({ "x": 7, "z": "" })
            ),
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
}
