use cassiopeia_mapping::{
    compiled::compiled_entity_template::CompiledEntityTemplate,
    document::entity_label::EntityLabel,
    template::{item_position::ItemPosition, record_bindings::RecordBindings},
};
use std::fmt::{Display, Formatter, Result as FmtResult};

/// The entity of a mapping format v5 document that a diagnostic names a declaration of: the label
/// of its entity template and, for an entity an `each` produced, the position of its item, written
/// `models[2]`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EntitySite {
    /// The label of the entity template.
    label: EntityLabel,
    /// The position of the item the entity was produced for, when an `each` produced it.
    item: Option<ItemPosition>,
}

impl EntitySite {
    /// The entity `template` produced for the record binding `bindings`, or `None` for a template of
    /// a mapping format v4 document, whose one entity template is named by no label.
    #[must_use]
    pub fn of(template: &CompiledEntityTemplate, bindings: &RecordBindings) -> Option<EntitySite> {
        template.id().namespaces().reads_entities().then(|| EntitySite {
            // The site is kept past the template it names, on the failure path only.
            label: template.label().clone(),
            item: bindings.item_position(),
        })
    }

    /// Every entity `template` produces, named by its label alone, for a loss tallied across all of
    /// them, or `None` for a template of a mapping format v4 document.
    #[must_use]
    pub fn of_template(template: &CompiledEntityTemplate) -> Option<EntitySite> {
        EntitySite::of(template, &RecordBindings::none())
    }

    /// The entity of the entity template `label`, produced for the item at `item`, if any.
    #[must_use]
    pub const fn new(label: EntityLabel, item: Option<ItemPosition>) -> EntitySite {
        EntitySite { label, item }
    }

    /// The label of the entity template, without the position of the item.
    #[must_use]
    pub const fn label(&self) -> &EntityLabel {
        &self.label
    }
}

// Manual because the item's position is written in brackets only when there is one, which no derive
// format string expresses.
impl Display for EntitySite {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        match self.item {
            Some(item) => write!(formatter, "{}[{item}]", self.label),
            None => write!(formatter, "{}", self.label),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::entity_site::EntitySite;
    use cassiopeia_mapping::{
        document::entity_label::EntityLabel,
        template::{item_position::ItemPosition, runner::TemplateRunner},
    };
    use cassiopeia_mapping_v4::read::compile;
    use pretty_assertions::assert_eq;
    use std::path::Path;

    #[test]
    fn an_entity_is_named_by_its_label_and_the_position_of_its_item() {
        let label = EntityLabel::new("models").unwrap();

        assert_eq!(EntitySite::new(label.clone(), Some(ItemPosition::of_index(1))).to_string(), "models[2]");
        assert_eq!(EntitySite::new(label, None).to_string(), "models");
    }

    #[test]
    fn the_entities_of_a_v4_template_are_named_by_no_label() {
        let document = r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "{{ id }}" }, attributes: {} }"#;
        let (mapping, _) = compile(document, Path::new("sensor.json5"), &mut TemplateRunner::new()).unwrap();

        assert_eq!(EntitySite::of_template(&mapping.entities()[0]), None);
    }

    #[test]
    fn the_label_of_an_entity_leaves_out_the_position_of_its_item() {
        let site = EntitySite::new(EntityLabel::new("models").unwrap(), Some(ItemPosition::of_index(1)));

        assert_eq!(site.label().as_str(), "models");
    }
}
