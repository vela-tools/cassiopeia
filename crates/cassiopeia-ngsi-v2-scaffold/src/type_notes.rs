use crate::scaffold_note::ScaffoldNote;
use cassiopeia_ngsi_v2::entity::entity_type::EntityType;
use derive_more::Display;

/// The notes on the mapping of one NGSI-v2 entity type, in the order the rules met them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeNotes {
    /// The type, as served.
    entity_type: EntityType,
    /// The notes.
    notes: Vec<ScaffoldNote>,
}

impl TypeNotes {
    /// The notes `notes` on the mapping of `entity_type`.
    #[must_use]
    pub const fn new(entity_type: EntityType, notes: Vec<ScaffoldNote>) -> TypeNotes {
        TypeNotes { entity_type, notes }
    }

    /// The type, as served.
    #[must_use]
    pub const fn entity_type(&self) -> &EntityType {
        &self.entity_type
    }

    /// The notes, in the order the rules met them.
    #[must_use]
    pub fn notes(&self) -> &[ScaffoldNote] {
        &self.notes
    }

    /// Each note as the line that names its type.
    pub fn lines(&self) -> impl Iterator<Item = NoteLine<'_>> {
        self.notes.iter().map(|note| NoteLine {
            entity_type: &self.entity_type,
            note,
        })
    }
}

/// One note as a line for whoever reads the mappings: the type, as served, then the note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
#[display("`{entity_type}`: {note}")]
pub struct NoteLine<'n> {
    /// The type the note is about.
    entity_type: &'n EntityType,
    /// The note.
    note: &'n ScaffoldNote,
}

#[cfg(test)]
mod tests {
    use crate::{
        scaffold_note::{NotedMember, ScaffoldNote},
        type_notes::TypeNotes,
    };
    use cassiopeia_ngsi_v2::{attribute_name::AttributeName, entity::entity_type::EntityType};
    use pretty_assertions::assert_eq;

    #[test]
    fn each_line_names_the_type_then_the_note() {
        let notes = TypeNotes::new(
            EntityType::from("Device".to_owned()),
            vec![
                ScaffoldNote::JsonProperty {
                    member: NotedMember::Attribute(AttributeName::from("config".to_owned())),
                },
                ScaffoldNote::DataModels { models: Vec::new() },
            ],
        );

        assert_eq!(
            notes.lines().map(|line| line.to_string()).collect::<Vec<_>>(),
            [
                "`Device`: a value of `config` holds a key a broker would expand; it is written as a JsonProperty",
                "`Device`: Smart Data Models of its name, which dataModel could name: "
            ]
        );
    }
}
