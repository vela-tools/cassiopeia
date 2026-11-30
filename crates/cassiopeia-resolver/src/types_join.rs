use cassiopeia_mapping::compiled::compiled_entity_template::CompiledEntityTemplate;
use cassiopeia_ngsi_ld::{entity::ngsi_ld_uri::NgsiLdUri, typings::Typings};
use std::sync::Arc;

/// One entity id that entity templates of different typings gave, so the entity written for it is of
/// the types and follows the models of each (ETSI GS CIM 009 v1.9.1 clause 4.16).
///
/// Templates giving one id join on purpose, as a static mapping and a temporal one of the same entity
/// do; when their types or models differ, the shared id may instead be two different things colliding,
/// which is what the author has to be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypesJoin {
    /// The entity id the templates gave.
    pub id: NgsiLdUri,
    /// The typing of each template, in the order the templates contributed.
    pub typings: Typings,
}

impl TypesJoin {
    /// Finds the join of different typings among the entity templates contributing to the id `id`,
    /// in the order they contributed.
    #[must_use]
    pub fn among<'a>(id: &NgsiLdUri, templates: impl IntoIterator<Item = &'a CompiledEntityTemplate>) -> Option<TypesJoin> {
        let typings: Typings = templates.into_iter().map(|template| Arc::clone(template.typing())).collect();
        typings.are_joined().then(|| TypesJoin {
            // The join outlives the borrowed id the assembly scan holds.
            id: id.clone(),
            typings,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::types_join::TypesJoin;
    use cassiopeia_mapping::{compiled::compiled_entity_template::CompiledEntityTemplate, template::runner::TemplateRunner};
    use cassiopeia_mapping_v4::read::compile;
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    /// The entity template of a mapping format v4 document following the data model `model`.
    fn template(model: &str) -> Arc<CompiledEntityTemplate> {
        let document = format!(r#"{{ version: "v4", dataModel: "{model}", identity: {{ entityName: "{{{{ id }}}}" }}, attributes: {{}} }}"#);
        Arc::clone(&compile(&document, Path::new("m.json5"), &mut TemplateRunner::new()).unwrap().0.entities()[0])
    }

    fn place() -> NgsiLdUri {
        "urn:ngsi-ld:Place:1".parse().unwrap()
    }

    #[test]
    fn templates_of_different_types_giving_one_id_are_a_join_of_their_typings_in_order() {
        let (building, venue) = (template("Building"), template("Venue"));

        let join = TypesJoin::among(&place(), [&*building, &*venue, &*building]).unwrap();

        assert_eq!(join.id, place());
        assert_eq!(
            join.typings.iter().map(|typing| typing.types().to_string()).collect::<Vec<_>>(),
            ["Building", "Venue"]
        );
    }

    #[test]
    fn templates_of_one_type_following_different_models_are_a_join() {
        let fiware = template("dataModel.Building/Building");
        let saref = template("dataModel.S4BLDG/Building");

        assert!(TypesJoin::among(&place(), [&*fiware, &*saref]).is_some());
    }

    #[test]
    fn templates_of_one_typing_or_one_template_alone_are_no_join() {
        let (first, second) = (template("Building"), template("Building"));

        assert_eq!(TypesJoin::among(&place(), [&*first, &*second]), None);
        assert_eq!(TypesJoin::among(&place(), [&*first]), None);
    }
}
