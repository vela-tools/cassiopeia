use crate::scaffold_note::ScaffoldNote;
use cassiopeia_ngsi_ld::entity::entity_types::EntityTypes;

/// A first mapping of one NGSI-v2 entity type: the NGSI-LD type its entities are written as, the
/// mapping printed as mapping format v5, and the notes of what a person has to check before it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScaffoldedMapping {
    /// The NGSI-LD type the mapping writes its entities as.
    entity_types: EntityTypes,
    /// The mapping, printed as mapping format v5, which reads back as the mapping printed.
    text: String,
    /// The notes, in the order the rules met them.
    notes: Vec<ScaffoldNote>,
}

impl ScaffoldedMapping {
    /// The mapping printed as `text`, writing entities of `entity_types`, with `notes`.
    #[must_use]
    pub(crate) const fn new(entity_types: EntityTypes, text: String, notes: Vec<ScaffoldNote>) -> ScaffoldedMapping {
        ScaffoldedMapping { entity_types, text, notes }
    }

    /// The NGSI-LD type the mapping writes its entities as.
    #[must_use]
    pub const fn entity_types(&self) -> &EntityTypes {
        &self.entity_types
    }

    /// The mapping, printed as mapping format v5.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The notes, in the order the rules met them.
    #[must_use]
    pub fn notes(&self) -> &[ScaffoldNote] {
        &self.notes
    }

    /// The NGSI-LD type, the printed mapping and the notes, taken out of the mapping.
    #[must_use]
    pub fn into_parts(self) -> (EntityTypes, String, Vec<ScaffoldNote>) {
        (self.entity_types, self.text, self.notes)
    }
}
