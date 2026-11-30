use crate::document::entity_label::EntityLabel;
use cassiopeia_ngsi_ld::entity::attribute_path::AttributePath;
use std::{
    fmt::{Display, Formatter, Result as FmtResult},
    path::Path,
    sync::Arc,
};

/// Where an attribute is declared: the mapping document, the entity template of a mapping format v5
/// document, and the attribute's path from its top-level attribute down.
///
/// A check that runs once the run knows the `@context`, after the document has loaded, names the
/// attribute it refuses by this, as a refusal while the document loads names the declaration and
/// the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributeLocation {
    /// The mapping document declaring the attribute.
    pub document: Arc<Path>,
    /// The entity template declaring it, for a mapping format v5 document, which names every
    /// declaration by the label of its entity template.
    pub entity: Option<EntityLabel>,
    /// The attribute, from its top-level attribute down.
    pub attribute: AttributePath,
}

// Manual because the attribute is written beneath the label of its entity template only when there is
// one, which no derive writes for an optional field.
impl Display for AttributeLocation {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        match &self.entity {
            Some(entity) => write!(formatter, "`{entity}.{}`", self.attribute)?,
            None => write!(formatter, "`{}`", self.attribute)?,
        }
        write!(formatter, " in the mapping document at '{}'", self.document.display())
    }
}

#[cfg(test)]
mod tests {
    use crate::{attribute_location::AttributeLocation, document::entity_label::EntityLabel};
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    fn due(entity: Option<&str>) -> AttributeLocation {
        AttributeLocation {
            document: Arc::from(Path::new("stations.json5")),
            entity: entity.map(|label| EntityLabel::new(label).unwrap()),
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
