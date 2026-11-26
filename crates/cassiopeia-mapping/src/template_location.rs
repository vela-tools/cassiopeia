use crate::{document::entity_label::EntityLabel, template_site::TemplateSite};
use std::{
    fmt::{Display, Formatter, Result as FmtResult},
    path::Path,
    sync::Arc,
};

/// Where a template is declared: the mapping document, the entity template of a mapping format v5
/// document, and the site within it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateLocation {
    /// The mapping document holding the template.
    pub document: Arc<Path>,
    /// The entity template the site is in, for a mapping format v5 document, which names every
    /// declaration by the label of its entity template, so two entity templates declaring an
    /// attribute of one name are told apart. Shared, since every location of one entity template
    /// names it.
    pub entity: Option<Arc<EntityLabel>>,
    /// The site within the document, or within its entity template.
    pub site: TemplateSite,
}

impl TemplateLocation {
    /// The site `site` of the document at `document`, which holds one entity template.
    #[must_use]
    pub const fn new(document: Arc<Path>, site: TemplateSite) -> TemplateLocation {
        TemplateLocation { document, entity: None, site }
    }

    /// The site `site` of the entity template `entity` of the document at `document`.
    #[must_use]
    pub const fn in_entity(document: Arc<Path>, entity: Arc<EntityLabel>, site: TemplateSite) -> TemplateLocation {
        TemplateLocation {
            document,
            entity: Some(entity),
            site,
        }
    }
}

// Manual because a site of an entity template is written beneath its label, which no derive writes
// for an optional field.
impl Display for TemplateLocation {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        match (&self.entity, &self.site) {
            (None, site) => write!(formatter, "{site}")?,
            (Some(entity), TemplateSite::Attribute(path)) => write!(formatter, "attribute `{entity}.{path}`")?,
            (
                Some(entity),
                site @ (TemplateSite::EntityName
                | TemplateSite::Id
                | TemplateSite::Scope
                | TemplateSite::ExpiresAt
                | TemplateSite::Each
                | TemplateSite::ObservedAt),
            ) => write!(formatter, "`{entity}.{site}`")?,
        }
        write!(formatter, " template in the mapping document at '{}'", self.document.display())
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
            TemplateLocation::in_entity(document, station, TemplateSite::Id).to_string(),
            "`station.id` template in the mapping document at 'stations.json5'"
        );
    }
}
