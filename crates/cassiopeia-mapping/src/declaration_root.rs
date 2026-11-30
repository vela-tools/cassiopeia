use crate::document::entity_label::EntityLabel;
use std::{
    fmt::{Display, Formatter, Result as FmtResult},
    path::Path,
    sync::Arc,
};

/// The mapping document a declaration is in and, for a mapping format v5 document, the entity
/// template it belongs to, which the declaration is named beneath.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclarationRoot {
    /// The mapping document.
    pub document: Arc<Path>,
    /// The entity template, for a mapping format v5 document, which names every declaration by the
    /// label of its entity template, so two entity templates declaring an attribute of one name are
    /// told apart. Shared, since every declaration of one entity template names it.
    pub entity: Option<Arc<EntityLabel>>,
}

impl DeclarationRoot {
    /// The declarations of the entity template `entity` of the document at `document`, or of the
    /// document's one entity template when `entity` is `None`.
    #[must_use]
    pub const fn new(document: Arc<Path>, entity: Option<Arc<EntityLabel>>) -> DeclarationRoot {
        DeclarationRoot { document, entity }
    }

    /// Writes `declaration` in backticks, beneath the label of the entity template when there is
    /// one, such as `` `station.due.accuracy` ``.
    pub(crate) fn write_named(&self, formatter: &mut Formatter<'_>, declaration: &dyn Display) -> FmtResult {
        match &self.entity {
            Some(entity) => write!(formatter, "`{entity}.{declaration}`"),
            None => write!(formatter, "`{declaration}`"),
        }
    }

    /// Writes the document, as `the mapping document at '<path>'`.
    pub(crate) fn write_document(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        write!(formatter, "the mapping document at '{}'", self.document.display())
    }
}

#[cfg(test)]
mod tests {
    use crate::{declaration_root::DeclarationRoot, document::entity_label::EntityLabel};
    use pretty_assertions::assert_eq;
    use std::{
        fmt::{Display, Formatter, Result as FmtResult},
        path::Path,
        sync::Arc,
    };

    /// The declaration `due` named beneath a root, in its document.
    struct Due(DeclarationRoot);

    // Manual because the test writes the root's two parts around a declaration, which no derive does.
    impl Display for Due {
        fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
            self.0.write_named(formatter, &"due")?;
            formatter.write_str(" in ")?;
            self.0.write_document(formatter)
        }
    }

    fn root(entity: Option<&str>) -> DeclarationRoot {
        DeclarationRoot::new(
            Arc::from(Path::new("stations.json5")),
            entity.map(|label| Arc::new(EntityLabel::new(label).unwrap())),
        )
    }

    #[test]
    fn a_declaration_is_named_beneath_its_entity_template_and_in_its_document() {
        assert_eq!(
            Due(root(Some("station"))).to_string(),
            "`station.due` in the mapping document at 'stations.json5'"
        );
    }

    #[test]
    fn a_declaration_of_a_document_of_one_entity_template_is_named_by_itself() {
        assert_eq!(Due(root(None)).to_string(), "`due` in the mapping document at 'stations.json5'");
    }
}
