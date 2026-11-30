use crate::declaration_root::DeclarationRoot;
use cassiopeia_ngsi_ld::entity::attribute_path::AttributePath;
use std::fmt::{Display, Formatter, Result as FmtResult};

/// Where an attribute is declared: the mapping document and entity template it belongs to, and the
/// attribute's path from its top-level attribute down.
///
/// A check that runs once the run knows the `@context`, after the document has loaded, names the
/// attribute it refuses by this, as a refusal while the document loads names the declaration and
/// the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributeLocation {
    /// The document and entity template declaring the attribute.
    pub root: DeclarationRoot,
    /// The attribute, from its top-level attribute down.
    pub attribute: AttributePath,
}

// Manual because the attribute is written beneath its root, which no derive writes.
impl Display for AttributeLocation {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        self.root.write_named(formatter, &self.attribute)?;
        formatter.write_str(" in ")?;
        self.root.write_document(formatter)
    }
}

#[cfg(test)]
mod tests {
    use crate::{attribute_location::AttributeLocation, declaration_root::DeclarationRoot, document::entity_label::EntityLabel};
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    fn due(entity: Option<&str>) -> AttributeLocation {
        AttributeLocation {
            root: DeclarationRoot::new(
                Arc::from(Path::new("stations.json5")),
                entity.map(|label| Arc::new(EntityLabel::new(label).unwrap())),
            ),
            attribute: AttributePath::new(NameBuf::new("due").unwrap(), vec![NameBuf::new("accuracy").unwrap()], Vec::new()),
        }
    }

    #[test]
    fn a_v5_attribute_is_named_beneath_its_entity_template_in_its_document() {
        assert_eq!(
            due(Some("station")).to_string(),
            "`station.due.accuracy` in the mapping document at 'stations.json5'"
        );
    }

    #[test]
    fn a_v4_attribute_is_named_by_its_path_alone_in_its_document() {
        assert_eq!(due(None).to_string(), "`due.accuracy` in the mapping document at 'stations.json5'");
    }
}
