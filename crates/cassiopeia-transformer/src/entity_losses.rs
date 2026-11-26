use crate::qualifier_losses::QualifierLosses;
use cassiopeia_ir::entity_site::EntitySite;

/// A batch's [`QualifierLosses`], with the entity of a mapping format v5 document whose attributes
/// are being built, which a loss names the attribute beneath: `models[2].temperature`, or
/// `flight.temperature`.
///
/// An entity of a mapping format v4 document, whose one entity template is named by no label, is
/// named by no site, and its attributes are named alone.
#[derive(Clone, Copy)]
pub struct EntityLosses<'a> {
    /// Where the batch's losses are recorded.
    pub sinks: &'a QualifierLosses,
    /// The entity template, and the item of its `each`, that produced the entity.
    pub site: Option<&'a EntitySite>,
}

#[cfg(test)]
mod tests {
    use crate::qualifier_losses::QualifierLosses;
    use cassiopeia_ir::entity_site::EntitySite;
    use cassiopeia_mapping::{document::entity_label::EntityLabel, template::item_position::ItemPosition};
    use pretty_assertions::assert_eq;

    #[test]
    fn the_losses_of_an_entity_carry_its_site_beside_the_sinks_of_the_batch() {
        let losses = QualifierLosses::new();
        let site = EntitySite::new(EntityLabel::new("models").unwrap(), Some(ItemPosition::of_index(1)));

        assert_eq!(losses.of_entity(Some(&site)).site.map(ToString::to_string), Some("models[2]".to_owned()));
        assert_eq!(losses.of_entity(None).site.map(ToString::to_string), None);
        assert!(losses.of_entity(None).sinks.timestamps.is_empty());
    }
}
