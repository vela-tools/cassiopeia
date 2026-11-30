use crate::editor::{
    conversion_error::ConversionError,
    editor_reading::EditorReading,
    mapped_tree::{MappedAttribute, MappedTree, MappedValue},
};
use cassiopeia_mapping::{
    document::{member_name::MemberName, structured_value::StructuredValue, template_form::Written, value_declaration::ValueDeclaration},
    template::{TemplateSource, source_rewrite::with_trailing_filter},
};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use indexmap::IndexMap;
use vec1::Vec1;

/// The type every point a `GeoProperty` builds from its coordinates is written with (RFC 7946
/// clause 3.1.2).
const POINT: &str = "Point";

/// The value declaration of an attribute read from `value`: one template, several gathered into an
/// array, or an object assembled from members.
///
/// # Errors
/// Returns [`ConversionError::MemberReading`] for a member whose reading no `as_*` filter applies
/// to its source template.
pub fn attribute_value(value: &MappedValue<'_>) -> Result<ValueDeclaration<Written>, ConversionError> {
    match value {
        MappedValue::Parts(parts) => Ok(parts_value(parts).into()),
        MappedValue::Members(members) => object_value(members).map(ValueDeclaration::from),
    }
}

/// The value declaration of a `GeoProperty` named `attribute` read from `value`: one template for
/// the whole geometry, or, from two or three templates, a Point whose coordinates they are (RFC 7946
/// clause 3.1.2).
///
/// # Errors
/// Returns [`ConversionError::PointCoordinates`] for any other number of templates, and the errors
/// of [`attribute_value`] for an object assembled from members.
pub fn geometry_value(attribute: &NameBuf, value: &MappedValue<'_>) -> Result<ValueDeclaration<Written>, ConversionError> {
    let MappedValue::Parts(parts) = value else {
        return attribute_value(value);
    };
    match parts.as_slice() {
        [whole] => Ok(template(whole).into()),
        coordinates @ ([_, _] | [_, _, _]) => {
            let mut point = IndexMap::new();
            point.insert(MemberName::from("type".to_owned()), StructuredValue::Template(TemplateSource::new(POINT)));
            point.insert(
                MemberName::from("coordinates".to_owned()),
                StructuredValue::Array(coordinates.iter().copied().map(template).collect()),
            );
            Ok(ValueDeclaration::Structured(StructuredValue::Object(point)))
        }
        other => Err(ConversionError::PointCoordinates {
            // The refusal outlives the document the name is read from.
            attribute: attribute.clone(),
            parts: other.len(),
        }),
    }
}

/// The one template a value is read from, or several gathered into an array.
fn parts_value(parts: &Vec1<&TemplateSource>) -> StructuredValue<Written> {
    match parts.as_slice() {
        [single] => template(single),
        several => StructuredValue::Array(several.iter().copied().map(template).collect()),
    }
}

/// The object `members` assemble, each member read from its own templates, through the `as_*`
/// filter its reading names, or assembled from its own members.
fn object_value(members: &MappedTree<'_>) -> Result<StructuredValue<Written>, ConversionError> {
    members
        .iter()
        .map(|(key, member)| {
            let name = MemberName::from(key.to_string());
            let value = member_value(&name, member)?;
            Ok((name, value))
        })
        .collect::<Result<IndexMap<MemberName, StructuredValue<Written>>, ConversionError>>()
        .map(StructuredValue::Object)
}

/// The value of the member `name` of an object.
fn member_value(name: &MemberName, member: &MappedAttribute<'_>) -> Result<StructuredValue<Written>, ConversionError> {
    let parts = match &member.value {
        MappedValue::Members(members) => return object_value(members),
        MappedValue::Parts(parts) => parts,
    };
    let reading = member.attribute.reading;
    let filtered = parts.try_mapped_ref(|part| match reading {
        EditorReading::AsRead => Ok(template(part)),
        EditorReading::Named(named) => {
            with_trailing_filter(part, named.filter())
                .map(StructuredValue::Template)
                .ok_or_else(|| ConversionError::MemberReading {
                    // The refusal outlives the tree the member is read from.
                    member: name.clone(),
                    reading,
                })
        }
        EditorReading::Time(_) => Err(ConversionError::MemberReading {
            // The refusal outlives the tree the member is read from.
            member: name.clone(),
            reading,
        }),
    })?;
    Ok(match <[StructuredValue<Written>; 1]>::try_from(filtered.into_vec()) {
        Ok([single]) => single,
        Err(several) => StructuredValue::Array(several),
    })
}

/// The value read from the template `part`.
fn template(part: &TemplateSource) -> StructuredValue<Written> {
    // The model owns its templates, apart from the editing tree they are typed in.
    StructuredValue::Template(part.clone())
}
