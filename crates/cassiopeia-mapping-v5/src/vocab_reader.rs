use crate::{
    reader::Reader,
    template_text::{ItemScope, has_template_syntax, uri_template},
};
use cassiopeia_mapping::{
    document::{template_form::Written, vocab_template::VocabTemplate},
    error::Result,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
};
use cassiopeia_ngsi_ld::entity::attribute::vocab_term::VocabTerm;
use serde_json::Value as JsonValue;
use vec1::Vec1;

/// Reads the `vocab` at `path`: one value, or an array of them (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.20.2). Text with no template syntax is a literal value, checked here; any other text is a
/// URI template whose rendered text is checked per record.
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) for a literal
/// that is no vocab value, a template that can never render one, a value that is no text, and an
/// empty array.
pub(crate) fn read_vocab(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue) -> Result<Vec1<VocabTemplate<Written>>> {
    let terms = match value {
        JsonValue::Array(items) => items
            .into_iter()
            .enumerate()
            .map(|(index, item)| read_term(reader, &path.element(index), item))
            .collect::<Result<Vec<VocabTemplate<Written>>>>()?,
        single @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Object(_)) => {
            vec![read_term(reader, path, single)?]
        }
    };
    Vec1::try_from_vec(terms).map_err(|_| reader.refuse(path, RefusalReason::EmptyVocab))
}

/// The one vocab value at `path`.
fn read_term(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue) -> Result<VocabTemplate<Written>> {
    let text = reader.text(path, value)?;
    if has_template_syntax(&text) {
        Ok(VocabTemplate::Template(uri_template(reader, path, text, ItemScope::Outside)?))
    } else {
        VocabTerm::new(&text)
            .map(VocabTemplate::Literal)
            .map_err(|source| reader.refuse(path, RefusalReason::VocabLiteral(source)))
    }
}
