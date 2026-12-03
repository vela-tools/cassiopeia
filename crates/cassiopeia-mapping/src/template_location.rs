use crate::{declaration_root::DeclarationRoot, document::entity_label::EntityLabel, template_site::TemplateSite};
use std::{
    fmt::{Display, Formatter, Result as FmtResult},
    path::Path,
    sync::Arc,
};

/// Where a template is declared: the mapping document and entity template it belongs to, and the
/// site within it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateLocation {
    /// The document and entity template holding the template.
    pub root: DeclarationRoot,
    /// The site within the document, or within its entity template.
    pub site: TemplateSite,
}

impl TemplateLocation {
    /// The site `site` of the document at `document`, which holds one entity template.
    #[must_use]
    pub const fn new(document: Arc<Path>, site: TemplateSite) -> TemplateLocation {
        TemplateLocation {
            root: DeclarationRoot::new(document, None),
            site,
        }
    }

    /// The site `site` of the entity template `entity` of the document at `document`.
    #[must_use]
    pub const fn in_entity(document: Arc<Path>, entity: Arc<EntityLabel>, site: TemplateSite) -> TemplateLocation {
        TemplateLocation {
            root: DeclarationRoot::new(document, Some(entity)),
            site,
        }
    }
}

// Manual because a site of an entity template is written beneath its label, which no derive writes
// for an optional field.
impl Display for TemplateLocation {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        match (&self.root.entity, &self.site) {
            (None, site) => write!(formatter, "{site}")?,
            (Some(_), TemplateSite::Attribute(path)) => {
                formatter.write_str("attribute ")?;
                self.root.write_named(formatter, path)?;
            }
            (Some(_), TemplateSite::AttributeEach(path)) => {
                formatter.write_str("`each` of attribute ")?;
                self.root.write_named(formatter, path)?;
            }
            (
                Some(_),
                site @ (TemplateSite::EntityName
                | TemplateSite::Id
                | TemplateSite::Scope
                | TemplateSite::ExpiresAt
                | TemplateSite::Each
                | TemplateSite::ObservedAt),
            ) => self.root.write_named(formatter, site)?,
        }
        formatter.write_str(" template in ")?;
        self.root.write_document(formatter)
    }
}

#[cfg(test)]
mod tests {
    use crate::{document::entity_label::EntityLabel, template_location::TemplateLocation, template_site::TemplateSite};
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    #[test]
    fn a_location_names_the_site_and_the_document() {
        let location = TemplateLocation::new(
            Arc::from(Path::new("/maps/sensor.json5")),
            TemplateSite::Attribute(AttributePath::top_level(NameBuf::new("temperature").unwrap())),
        );

        assert_eq!(
            location.to_string(),
            "attribute `temperature` template in the mapping document at '/maps/sensor.json5'"
        );
    }

    #[test]
    fn an_identity_location_names_the_identity_key() {
        let location = TemplateLocation::new(Arc::from(Path::new("sensor.json5")), TemplateSite::EntityName);

        assert_eq!(location.to_string(), "identity.entityName template in the mapping document at 'sensor.json5'");
    }

    #[test]
    fn a_site_of_an_entity_template_is_named_beneath_its_label() {
        let document: Arc<Path> = Arc::from(Path::new("stations.json5"));
        let station = Arc::new(EntityLabel::new("station").unwrap());
        let path = AttributePath::new(NameBuf::new("temperature").unwrap(), vec![NameBuf::new("accuracy").unwrap()], Vec::new());

        assert_eq!(
            TemplateLocation::in_entity(Arc::clone(&document), Arc::clone(&station), TemplateSite::Attribute(path)).to_string(),
            "attribute `station.temperature.accuracy` template in the mapping document at 'stations.json5'"
        );
        assert_eq!(
            TemplateLocation::in_entity(Arc::clone(&document), Arc::clone(&station), TemplateSite::Id).to_string(),
            "`station.id` template in the mapping document at 'stations.json5'"
        );
        assert_eq!(
            TemplateLocation::in_entity(
                document,
                station,
                TemplateSite::AttributeEach(Box::new(AttributePath::top_level(NameBuf::new("count").unwrap())))
            )
            .to_string(),
            "`each` of attribute `station.count` template in the mapping document at 'stations.json5'"
        );
    }
}
