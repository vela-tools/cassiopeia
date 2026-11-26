use cassiopeia_diagnostic::{context_field::ContextField, entity_template_name::EntityTemplateName};
use cassiopeia_ir::sited::Sited;

/// The context field naming the entity template of a mapping format v5 document that `declared` is
/// declared in, or `None` for a declaration of a mapping format v4 document, whose one entity
/// template is named by no label.
///
/// Only the label is named, never the position of the item an `each` produced the entity for: two
/// templates that declare an attribute of one name are two findings, while the items of one template
/// stay one finding that the terminal counts.
pub(crate) fn entity_template_field<K>(declared: &Sited<K>) -> Option<ContextField> {
    declared
        .entity()
        .as_ref()
        .map(|site| ContextField::EntityTemplate(EntityTemplateName::from(site.label())))
}

#[cfg(test)]
mod tests {
    use crate::stages::entity_template_field::entity_template_field;
    use cassiopeia_diagnostic::{context_field::ContextField, entity_template_name::EntityTemplateName};
    use cassiopeia_ir::{entity_site::EntitySite, sited::Sited};
    use cassiopeia_mapping::{document::entity_label::EntityLabel, template::item_position::ItemPosition};
    use cassiopeia_ngsi_ld::entity::name::NameBuf;
    use pretty_assertions::assert_eq;

    fn code() -> NameBuf {
        NameBuf::new("code").expect("valid name")
    }

    fn models(index: Option<usize>) -> EntitySite {
        EntitySite::new(EntityLabel::new("models").expect("valid label"), index.map(ItemPosition::of_index))
    }

    #[test]
    fn a_declaration_of_an_entity_template_names_the_template_without_the_item() {
        let expected = Some(ContextField::EntityTemplate(EntityTemplateName::new("models")));

        assert_eq!(entity_template_field(&Sited::new(Some(models(Some(2))), code())), expected);
        assert_eq!(entity_template_field(&Sited::new(Some(models(None)), code())), expected);
    }

    #[test]
    fn a_declaration_of_no_entity_names_no_template() {
        assert_eq!(entity_template_field(&Sited::new(None, code())), None);
    }
}
