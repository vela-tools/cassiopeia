use crate::entity_site::EntitySite;
use getset::Getters;
use std::fmt::{Display, Formatter, Result as FmtResult};

/// A declaration a diagnostic names, such as an attribute's path, with the entity of a mapping
/// format v5 document it is declared in: `models[2].code`, or `flight.delay`. A declaration of a
/// mapping format v4 document, whose one entity template is named by no label, is named alone:
/// `delay`.
///
/// Diagnostics are grouped by what they name, so one declaration of two entity templates, or of
/// two items of one, is reported apart.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Getters)]
#[getset(get = "pub")]
pub struct Sited<K> {
    /// The entity the declaration is declared in, for a mapping format v5 document.
    entity: Option<EntitySite>,
    /// The declaration.
    declaration: K,
}

impl<K> Sited<K> {
    /// The declaration `declaration` of the entity `entity`, if it is named by one.
    #[must_use]
    pub const fn new(entity: Option<EntitySite>, declaration: K) -> Sited<K> {
        Sited { entity, declaration }
    }

    /// The declaration, without the entity it is declared in.
    #[must_use]
    pub fn into_declaration(self) -> K {
        self.declaration
    }
}

// Manual because the entity is written before the declaration only when there is one, which no
// derive format string expresses.
impl<K: Display> Display for Sited<K> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        match &self.entity {
            Some(entity) => write!(formatter, "{entity}.{}", self.declaration),
            None => write!(formatter, "{}", self.declaration),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{entity_site::EntitySite, sited::Sited};
    use cassiopeia_mapping::{document::entity_label::EntityLabel, template::item_position::ItemPosition};
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_declaration_is_named_beneath_its_entity_when_it_has_one() {
        let code = AttributePath::top_level(NameBuf::new("code").unwrap());
        let models = EntitySite::new(EntityLabel::new("models").unwrap(), Some(ItemPosition::of_index(1)));

        assert_eq!(Sited::new(Some(models), code.clone()).to_string(), "models[2].code");
        assert_eq!(Sited::new(None, code).to_string(), "code");
    }
}
