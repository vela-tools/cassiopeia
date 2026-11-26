use derive_more::{AsRef, Display};

/// The label of one entity template of a mapping format v5 document, as a diagnostic names it, such
/// as `station` or `aircraft_models`.
///
/// A document declares several entity templates that may each declare an attribute of one name, so a
/// diagnostic about such an attribute names the template too, or two templates' findings would be
/// one. The name carries the template only, never which item of an `each` produced the entity, so
/// the findings of every item of one template stay one finding. The mapping model owns the grammar
/// of a label and builds every name from one, so a name is never validated again here.
#[derive(AsRef, Clone, Debug, Display, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[as_ref(str)]
pub struct EntityTemplateName(Box<str>);

impl EntityTemplateName {
    /// The name of the entity template labelled `label`.
    #[must_use]
    pub fn new(label: &str) -> EntityTemplateName {
        EntityTemplateName(Box::from(label))
    }

    /// The name as a string slice.
    #[must_use]
    pub const fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::entity_template_name::EntityTemplateName;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_name_is_rendered_as_the_label_it_was_built_from() {
        let name = EntityTemplateName::new("aircraft_models2");

        assert_eq!(name.as_str(), "aircraft_models2");
        assert_eq!(name.to_string(), "aircraft_models2");
    }
}
