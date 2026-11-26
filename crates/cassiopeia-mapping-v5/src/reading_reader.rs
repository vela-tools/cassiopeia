use crate::reader::Reader;
use cassiopeia_mapping::{
    conversion::reading_name::ReadingName,
    error::Result,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
};
use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
use serde_json::Value as JsonValue;
use std::str::FromStr;

/// The reading the `as` at `path` names for a declaration of `kind`.
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) for a value
/// that names no reading, and for a reading `kind` does not admit, naming the readings it does.
pub(crate) fn read_reading(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue, kind: NgsiLdAttributeKind) -> Result<ReadingName> {
    let JsonValue::String(text) = value else {
        return Err(reader.refuse(path, RefusalReason::ReadingNotNamed));
    };
    let reading = ReadingName::from_str(&text).map_err(|_| {
        reader.refuse(
            path,
            RefusalReason::UnknownReading {
                written: text.into_boxed_str(),
            },
        )
    })?;
    let admitted = ReadingName::admitted_by(kind);
    if admitted.contains(&reading) {
        Ok(reading)
    } else {
        Err(reader.refuse(path, RefusalReason::ReadingNotAdmitted { reading, kind, admitted }))
    }
}
