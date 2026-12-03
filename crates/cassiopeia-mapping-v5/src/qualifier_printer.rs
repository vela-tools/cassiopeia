use crate::{
    print_error::{PrintError, UnprintableConstruct},
    uri_printer::uri_text,
};
use cassiopeia_mapping::{
    conversion::{property_conversion::PropertyConversion, value_reading::ValueReading},
    document::{
        dataset_id_declaration::DatasetIdDeclaration,
        qualifiers::QualifierDeclaration,
        structured_value::StructuredValue,
        template_form::Written,
        value_declaration::ValueDeclaration,
    },
    refusal::declaration_path::DeclarationPath,
};
use cassiopeia_ngsi_ld::entity::dataset_reference::DatasetReference;
use serde_json::Value as JsonValue;

/// The text of the `observedAt`, `expiresAt` or `unitCode` at `path`: its one template, which v5
/// reads as text and judges where it is written.
///
/// # Errors
/// Returns [`PrintError`] for a qualifier that is not one template read as text.
pub(crate) fn print_qualifier(path: &DeclarationPath, qualifier: &QualifierDeclaration<Written>) -> Result<JsonValue, PrintError> {
    let ValueDeclaration::Structured(StructuredValue::Template(template)) = qualifier.value() else {
        return Err(PrintError::new(path.clone(), UnprintableConstruct::QualifierReading));
    };
    if qualifier.reading() != PropertyConversion::One(ValueReading::Text) {
        return Err(PrintError::new(path.clone(), UnprintableConstruct::QualifierReading));
    }
    Ok(JsonValue::String(template.as_str().to_owned()))
}

/// The text of the `datasetId` at `path`: its URI template, rendered for each record or for each item
/// of the declaration's `each`, or `@none` for the default instance (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.5.1).
///
/// # Errors
/// Returns [`PrintError`] for a `datasetId` read as mapping format v4 reads it, and for a URI
/// template that cannot be printed.
pub(crate) fn print_dataset_id(path: &DeclarationPath, dataset_id: &DatasetIdDeclaration<Written>) -> Result<JsonValue, PrintError> {
    match dataset_id {
        DatasetIdDeclaration::Uri(template) | DatasetIdDeclaration::Each { dataset_id: template, .. } => uri_text(path, template).map(JsonValue::String),
        DatasetIdDeclaration::DefaultInstance => Ok(JsonValue::String(DatasetReference::DEFAULT_INSTANCE.to_owned())),
        DatasetIdDeclaration::V4(_) => Err(PrintError::new(path.clone(), UnprintableConstruct::V4DatasetId)),
    }
}
