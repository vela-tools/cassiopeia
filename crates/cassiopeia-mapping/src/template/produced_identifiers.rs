use serde_json::Value as JsonValue;
use urn_rs::Urn;

/// The identifiers one entity template produced for a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProducedIdentifiers<'a> {
    /// The identifier of the one entity a template without `each` produced.
    One(&'a Urn),
    /// The identifiers of the entities a template with `each` produced, one per item in the order of
    /// the items.
    Each(Vec<&'a Urn>),
}

impl ProducedIdentifiers<'_> {
    /// The identifiers as a template reads them: one as its text, several as a list of their texts.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        match self {
            ProducedIdentifiers::One(id) => JsonValue::String(id.to_string()),
            ProducedIdentifiers::Each(ids) => JsonValue::Array(ids.iter().map(|id| JsonValue::String(id.to_string())).collect()),
        }
    }
}
