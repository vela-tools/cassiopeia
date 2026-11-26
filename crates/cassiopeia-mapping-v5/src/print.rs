use crate::{
    entity_printer::print_entity,
    json5_text::Json5Text,
    print_error::{PrintError, UnprintableConstruct},
};
use cassiopeia_mapping::{
    document::mapping_document::MappingDocument,
    mapping_version::MappingVersion,
    refusal::declaration_path::DeclarationPath,
    template::template_namespaces::TemplateNamespaces,
};
use serde_json::{Map, Value as JsonValue};

/// Prints a mapping document as mapping format v5 text, the inverse of reading one: reading the
/// text it prints gives the document, and printing that document again gives the same text.
///
/// The text is laid out as `mapping format` lays a document out, four spaces of indent with a
/// trailing comma after every member of a container that spans lines, and a container holding only
/// scalars on one line, and ends with a newline.
///
/// # Errors
/// Returns [`PrintError`] naming the first value of the document that reading v5 text never gives:
/// a construct that exists for mapping format v4 only, or a value v5 text writes another way.
pub fn print(document: &MappingDocument) -> Result<String, PrintError> {
    let root = DeclarationPath::document();
    if document.namespaces() != TemplateNamespaces::Entities {
        return Err(PrintError::new(root, UnprintableConstruct::V4Namespaces));
    }
    let entities = document
        .entities()
        .iter()
        .map(|(label, template)| Ok((label.to_string(), print_entity(&root.label(label), template)?)))
        .collect::<Result<Map<String, JsonValue>, PrintError>>()?;
    let mut top = Map::new();
    top.insert("version".to_owned(), JsonValue::String(MappingVersion::V5.to_string()));
    top.insert("entities".to_owned(), JsonValue::Object(entities));
    Ok(format!("{}\n", Json5Text::new(&JsonValue::Object(top))))
}
