use crate::reader::Reader;
use cassiopeia_geometry::{
    geometry::GeometryKind,
    lattice::check,
    policy::GeometryPolicy,
    strategy::{Altitude, ConversionStrategy, Winding},
    target::GeometryTarget,
};
use cassiopeia_mapping::{
    error::{MappingError, Result},
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
};
use serde::de::DeserializeOwned;
use serde_json::Value as JsonValue;
use strum::IntoEnumIterator;

/// Reads the `geometry` directive at `path`: the geometry type the value is built as, RFC 7946's
/// spelling, and what may be lost bringing a geometry to it (`convert`, `winding`, `altitude`).
///
/// # Errors
/// Returns [`MappingError::Refused`] for a key the directive does not hold, a value a member does
/// not take, and a conversion that can never reach the type.
pub(crate) fn read_geometry(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue) -> Result<(GeometryTarget, GeometryPolicy)> {
    let mut members = reader.object(path, value)?;
    let target = match members.shift_remove("type") {
        Some(written) => GeometryTarget::Coerce(geometry_kind(reader, &path.key("type"), written)?),
        None => GeometryTarget::Preserve,
    };
    let convert = members
        .shift_remove("convert")
        .map(|written| member::<ConversionStrategy>(reader, &path.key("convert"), written))
        .transpose()?;
    let winding = members
        .shift_remove("winding")
        .map(|written| member::<Winding>(reader, &path.key("winding"), written))
        .transpose()?;
    let altitude = members
        .shift_remove("altitude")
        .map(|written| member::<Altitude>(reader, &path.key("altitude"), written))
        .transpose()?;
    if let Some(key) = members.keys().next() {
        return Err(reader.refuse(&path.key(key), RefusalReason::GeometryKey));
    }
    check(target, convert).map_err(|source| reader.refuse(path, RefusalReason::Geometry(source)))?;
    let policy = GeometryPolicy::builder()
        .convert(convert)
        .winding(winding.unwrap_or_default())
        .altitude(altitude.unwrap_or_default())
        .build();
    Ok((target, policy))
}

/// The geometry type spelled at `path` as RFC 7946 clause 1.4 spells it, such as `LineString`.
fn geometry_kind(reader: &Reader<'_>, path: &DeclarationPath, written: JsonValue) -> Result<GeometryKind> {
    let text = reader.text(path, written)?;
    GeometryKind::iter().find(|kind| kind.to_string() == text).ok_or_else(|| {
        reader.refuse(
            path,
            RefusalReason::GeometryType {
                written: text.into_boxed_str(),
            },
        )
    })
}

/// The value of the member of a `geometry` directive at `path`, read as its kebab-case token.
fn member<T: DeserializeOwned>(reader: &Reader<'_>, path: &DeclarationPath, written: JsonValue) -> Result<T, MappingError> {
    // The written value is kept to be quoted should it be refused.
    let quoted = written.to_string();
    serde_json::from_value(written).map_err(|_| {
        reader.refuse(
            path,
            RefusalReason::GeometryMember {
                written: quoted.into_boxed_str(),
            },
        )
    })
}
