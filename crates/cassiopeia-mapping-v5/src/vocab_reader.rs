use crate::{
    reader::Reader,
    template_text::{TemplateRole, has_template_syntax, uri_template},
};
use cassiopeia_mapping::{
    conversion::value_reading::IdentifierReading,
    document::{template_form::Written, vocab_template::VocabTemplate},
    error::Result,
    reading::vocab_value::read_vocab_value,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
};
use cassiopeia_ngsi_ld::entity::attribute::vocab_term::VocabTerm;
use serde_json::Value as JsonValue;
use vec1::Vec1;

/// Reads the `vocab` at `path`: one value, or an array of them (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.20.2), each read as `reading` names. Text with no template syntax is a literal value, read
/// here, so a literal under a reading is held in its normal form; any other text is a URI template
/// whose rendered text is read per record.
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) for a literal
/// that is no vocab value, or not the identifier `reading` names, a template that can never render
/// one, a value that is no text, and an empty array.
pub(crate) fn read_vocab(
    reader: &Reader<'_>,
    path: &DeclarationPath,
    value: JsonValue,
    reading: Option<IdentifierReading>,
) -> Result<Vec1<VocabTemplate<Written>>> {
    let terms = match value {
        JsonValue::Array(items) => items
            .into_iter()
            .enumerate()
            .map(|(index, item)| read_term(reader, &path.element(index), item, reading))
            .collect::<Result<Vec<VocabTemplate<Written>>>>()?,
        single @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Object(_)) => {
            vec![read_term(reader, path, single, reading)?]
        }
    };
    Vec1::try_from_vec(terms).map_err(|_| reader.refuse(path, RefusalReason::EmptyVocab))
}

/// The one vocab value at `path`.
fn read_term(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue, reading: Option<IdentifierReading>) -> Result<VocabTemplate<Written>> {
    let text = reader.text(path, value)?;
    if has_template_syntax(&text) {
        return Ok(VocabTemplate::Template(uri_template(reader, path, text, TemplateRole::Member)?));
    }
    match reading {
        None => VocabTerm::new(&text)
            .map(VocabTemplate::Literal)
            .map_err(|source| reader.refuse(path, RefusalReason::VocabLiteral(source))),
        Some(reading) => read_vocab_value(&text, Some(reading))
            .map(VocabTemplate::Literal)
            .map_err(|required| reader.refuse(path, RefusalReason::VocabLiteralUnread { required })),
    }
}
