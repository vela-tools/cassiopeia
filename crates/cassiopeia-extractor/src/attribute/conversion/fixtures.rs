use crate::attribute::{
    conversion::{attribute_conversion::ConversionOutput, source_parts::SourceParts, value_conversion::ValueConversion},
    declared_value::DeclaredValue,
};
use cassiopeia_geometry::policy::GeometryPolicy;
use cassiopeia_ir::attribute_content::AttributeContent;
use cassiopeia_mapping::{
    conversion::{property_conversion::PropertyConversion, value_reading::ValueReading},
    reading::value_refusal::ValueRefusal,
    template::runner::TemplateRunner,
    transformation::Transformation,
};
use cassiopeia_mapping_v4::read::compile;
use cassiopeia_ngsi_ld::{
    entity::attribute::NgsiLdAttributeKind,
    value::{omitted_nulls::OmittedNulls, time_reading::TimeReading, types::Value},
};
use serde_json::{Value as JsonValue, json};
use smallvec::smallvec;
use std::path::Path;

/// The conversion the attribute `value` declares in a mapping format v4 document loads with.
fn loaded(attribute: &str) -> ValueConversion {
    let document = format!(r#"{{ version: "v4", dataModel: "Thing", identity: {{ entityName: "thing" }}, attributes: {{ value: {attribute} }} }}"#);
    let (mapping, _) = compile(&document, Path::new("conversion.json5"), &mut TemplateRunner::new()).unwrap();
    match DeclaredValue::of_declaration(mapping.entities()[0].attributes()[0].first()) {
        Some(DeclaredValue::Read { conversion, .. }) => conversion,
        other => panic!("expected a value read whole, got {other:?}"),
    }
}

/// The `transformation` member declaring `transformation`, or none.
fn transformation_member(transformation: Option<Transformation>) -> String {
    transformation.map_or_else(String::new, |transformation| format!(r#", transformation: "{transformation}""#))
}

/// The conversion a declaration of `kind` read from a source and naming no transformation loads
/// with.
pub(crate) fn default_of(kind: NgsiLdAttributeKind) -> ValueConversion {
    loaded(&format!(r#"{{ source: "{{{{ v }}}}", type: "{kind}" }}"#))
}

/// The conversion a declaration of `kind` read from a source under `transformation` loads with.
pub(crate) fn declared(kind: NgsiLdAttributeKind, transformation: Transformation) -> ValueConversion {
    loaded(&format!(
        r#"{{ source: "{{{{ v }}}}", type: "{kind}"{} }}"#,
        transformation_member(Some(transformation))
    ))
}

/// The conversion a `Property` read from a source under `transformation` loads with.
pub(crate) fn property(transformation: Transformation) -> ValueConversion {
    declared(NgsiLdAttributeKind::Property, transformation)
}

/// The conversion a mapping format v5 `Property` naming no reading loads with: its value read as the
/// record holds it.
pub(crate) fn read_as_it_is() -> ValueConversion {
    ValueConversion::Property(PropertyConversion::One(ValueReading::AsRead), GeometryPolicy::default())
}

/// The conversion a declaration of `kind` assembled from nested `mappings` under `transformation`,
/// or none, loads with.
pub(crate) fn assembled(kind: NgsiLdAttributeKind, transformation: Option<Transformation>) -> ValueConversion {
    loaded(&format!(
        r#"{{ type: "{kind}"{}, mappings: {{ street: {{ source: "{{{{ street }}}}" }} }} }}"#,
        transformation_member(transformation)
    ))
}

/// The conversion a `Property` assembled from nested `mappings` under `transformation` loads with.
pub(crate) fn assembled_property(transformation: Transformation) -> ValueConversion {
    assembled(NgsiLdAttributeKind::Property, Some(transformation))
}

/// The conversion one entry of a declared `languageMap` loads with.
pub(crate) const fn language_entry() -> ValueConversion {
    ValueConversion::LanguageText
}

/// `conversion` under `policy` in place of the policy its declaration states.
const fn under(conversion: ValueConversion, policy: GeometryPolicy) -> ValueConversion {
    match conversion {
        ValueConversion::Property(reading, _) => ValueConversion::Property(reading, policy),
        ValueConversion::GeoProperty(target, _, coordinates) => ValueConversion::GeoProperty(target, policy, coordinates),
        ValueConversion::ListProperty(reading, _) => ValueConversion::ListProperty(reading, policy),
        other @ (ValueConversion::JsonProperty(_) | ValueConversion::LanguageMap(_) | ValueConversion::LanguageText | ValueConversion::VocabProperty(_)) => {
            other
        }
    }
}

/// The one part the object `{"street": "Ring"}` is, as nested `mappings` would assemble it.
pub(crate) fn street() -> SourceParts {
    smallvec![json!({"street": "Ring"})]
}

/// Converts the parts into `O` under `policy`, or the policy the conversion's declaration states,
/// and returns what it produced with the nulls it counted.
fn converting<O: ConversionOutput>(
    parts: SourceParts,
    conversion: ValueConversion,
    policy: Option<&GeometryPolicy>,
) -> (Result<Option<O>, ValueRefusal>, OmittedNulls) {
    let mut omitted = OmittedNulls::default();
    let conversion = policy.map_or(conversion, |policy| under(conversion, *policy));
    let output = conversion.convert(parts, TimeReading::default(), &mut omitted);
    (output, omitted)
}

/// Applies a conversion with a fresh null count, which the caller does not inspect.
pub(crate) fn apply(parts: SourceParts, conversion: ValueConversion, policy: Option<&GeometryPolicy>) -> Result<Option<AttributeContent>, ValueRefusal> {
    converting(parts, conversion, policy).0
}

/// Reads the parts as a member of an object nested `mappings` assemble, and returns the raw JSON it
/// contributes with the nulls it counted.
pub(crate) fn member(parts: SourceParts, conversion: ValueConversion) -> (Result<Option<JsonValue>, ValueRefusal>, OmittedNulls) {
    converting(parts, conversion, None)
}

/// Applies a conversion expected to succeed with an NGSI-LD Value or with no value.
pub(crate) fn converted(parts: SourceParts, conversion: ValueConversion, policy: Option<&GeometryPolicy>) -> Option<Value> {
    apply(parts, conversion, policy).unwrap().map(|content| content.try_unwrap_value().unwrap())
}

/// Applies a conversion expected to succeed with raw JSON or with no value.
pub(crate) fn payload(parts: SourceParts, conversion: ValueConversion) -> Option<JsonValue> {
    apply(parts, conversion, None)
        .unwrap()
        .map(|content| JsonValue::from(content.try_unwrap_json().unwrap()))
}

/// Applies a conversion and returns what it produced with the nulls it left out of the value.
pub(crate) fn applied_counting(parts: SourceParts, conversion: ValueConversion) -> (Result<Option<AttributeContent>, ValueRefusal>, OmittedNulls) {
    converting(parts, conversion, None)
}

/// Applies a conversion expected to succeed with an NGSI-LD Value or with no value, and returns it
/// with the nulls it left out of the value.
pub(crate) fn omitted(parts: SourceParts, conversion: ValueConversion) -> (Option<Value>, OmittedNulls) {
    let (content, omitted) = applied_counting(parts, conversion);
    (content.unwrap().map(|content| content.try_unwrap_value().unwrap()), omitted)
}
