use crate::{
    compiled::{
        compiled_entity_template::CompiledEntityTemplate,
        entity_compilation::{EntityCompilation, compile_entity},
    },
    document::mapping_document::MappingDocument,
    error::Result,
    template::runner::TemplateRunner,
};
use std::{path::Path, sync::Arc};

/// A mapping document with every template compiled: the entity templates every pipeline stage
/// reads, in the order their entities are produced.
#[derive(Debug, Clone)]
pub struct CompiledMapping {
    /// The compiled entity templates, each shared by every fragment it produces.
    entities: Vec<Arc<CompiledEntityTemplate>>,
}

impl CompiledMapping {
    /// Compiles every template of `document`, whose file `origin` names it in a compile error,
    /// against `runner`.
    ///
    /// # Errors
    /// Returns the [`MappingError`](crate::error::MappingError) of the first entity template that
    /// cannot be compiled.
    pub fn compile(document: &MappingDocument, origin: &Path, runner: &mut TemplateRunner) -> Result<CompiledMapping> {
        let origin: Arc<Path> = Arc::from(origin);
        let mut templates = Vec::with_capacity(document.entities().len());
        let mut lent = Vec::new();
        for (label, template) in document.entities() {
            let EntityCompilation { template, declarer_reads } = compile_entity(label, template, document.namespaces(), &origin, runner)?;
            if let Some(declarer) = template.declarer() {
                // The label is kept past the borrow of the template it is read from.
                lent.push((declarer.entity().clone(), declarer_reads));
            }
            templates.push(template);
        }
        for (declaring, reads) in lent {
            if let Some(template) = templates.iter_mut().find(|template| *template.label() == declaring) {
                template.absorb_reads(reads);
            }
        }

        Ok(CompiledMapping {
            entities: templates.into_iter().map(Arc::new).collect(),
        })
    }

    /// The compiled entity templates, in the order their entities are produced.
    #[must_use]
    pub fn entities(&self) -> &[Arc<CompiledEntityTemplate>] {
        &self.entities
    }

    /// The entity templates the mapping declares as entities of its own, in order: every one but a
    /// mapping format v4 synthetic entity, which one of its relationships declares and which a run
    /// resolves no `@context` and no schema for.
    pub fn own_entities(&self) -> impl Iterator<Item = &Arc<CompiledEntityTemplate>> {
        self.entities.iter().filter(|template| template.declarer().is_none())
    }

    /// Whether any entity template ranks its records by an `observedAt`.
    #[must_use]
    pub fn is_temporal(&self) -> bool {
        self.entities.iter().any(|template| template.is_temporal())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        compilation_fixture::{NAMESPACES, keys, label, name, source, uri_template},
        compiled::{compiled_entity_template::CompiledEntityTemplate, compiled_mapping::CompiledMapping},
        conversion::{property_conversion::PropertyConversion, value_reading::ValueReading},
        document::{
            attribute_declaration::AttributeDeclaration,
            attribute_instances::AttributeInstances,
            each_declaration::EachDeclaration,
            entity_template::EntityTemplate,
            item_binding::ItemBinding,
            item_source::ItemSource,
            mapping_document::MappingDocument,
            property_declaration::{PropertyDeclaration, PropertyValue},
            qualifiers::{QualifierDeclaration, Qualifiers},
            structured_value::StructuredValue,
            template_form::Written,
            v4_declarer::V4Declarer,
            value_declaration::ValueDeclaration,
        },
        error::{MappingError, Result},
        template::{
            runner::TemplateRunner,
            uri::uri_template::{UriForm, UriTemplate},
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_geometry::policy::GeometryPolicy;
    use cassiopeia_ngsi_ld::entity::entity_types::EntityTypes;
    use indexmap::IndexMap;
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};
    use vec1::vec1;

    /// An entity template of the data model `data_model` whose `id` is `id`.
    fn entity(data_model: &str, id: &str) -> EntityTemplate {
        EntityTemplate::builder()
            .id(uri_template(id))
            .entity_type(EntityTypes::from(name(data_model)))
            .build()
    }

    /// An entity template with the one attribute `temperature`, observed at `{{ at }}`.
    fn observed_entity() -> EntityTemplate {
        let temperature = AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(PropertyValue::new(
                    ValueDeclaration::Structured(StructuredValue::Template(source("{{ t }}"))),
                    PropertyConversion::One(ValueReading::Text),
                    GeometryPolicy::default(),
                ))
                .qualifiers(Qualifiers::new(
                    None,
                    Some(QualifierDeclaration::new(
                        ValueDeclaration::Structured(StructuredValue::Template(source("{{ at }}"))),
                        PropertyConversion::One(ValueReading::Text),
                    )),
                    None,
                ))
                .build(),
        );
        EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
            .entity_type(EntityTypes::from(name("Sensor")))
            .attributes(IndexMap::from_iter([(name("temperature"), AttributeInstances::Single(Box::new(temperature)))]))
            .build()
    }

    /// The entity template `entity` as a synthetic entity declared by the relationship `hasOwner` of
    /// the entity template labelled `declaring`, one per item of `{{ tokens }}`, gated on `{{ gate }}`.
    fn declared_by(declaring: &str, entity: &EntityTemplate) -> EntityTemplate {
        let each: EachDeclaration<Written> = EachDeclaration::new(ItemSource::V4Tokens(vec1![source("{{ tokens }}")]), ItemBinding::PositionalRecord);
        let declarer = V4Declarer::new(
            label(declaring),
            name("hasOwner"),
            Some(UriTemplate::new(UriForm::Whole(source("{{ gate }}")), NAMESPACES)),
        );
        EntityTemplate::builder()
            .id(entity.id().clone())
            .entity_type(entity.entity_type().clone())
            .attributes(entity.attributes().clone())
            .each(Some(each))
            .declarer(Some(declarer))
            .build()
    }

    fn document(entities: Vec<(&str, EntityTemplate)>) -> MappingDocument {
        MappingDocument::new(
            NAMESPACES,
            entities.into_iter().map(|(entity_label, template)| (label(entity_label), template)).collect(),
        )
    }

    fn compile(document: &MappingDocument) -> Result<CompiledMapping> {
        CompiledMapping::compile(document, Path::new("sensor.json5"), &mut TemplateRunner::new())
    }

    fn labels<'a>(templates: impl Iterator<Item = &'a Arc<CompiledEntityTemplate>>) -> Vec<String> {
        templates.map(|template| template.label().to_string()).collect()
    }

    #[test]
    fn a_document_without_entity_templates_compiles_to_an_empty_non_temporal_mapping() {
        let mapping = compile(&document(Vec::new())).unwrap();

        assert!(mapping.entities().is_empty());
        assert_eq!(mapping.own_entities().count(), 0);
        assert!(!mapping.is_temporal());
    }

    #[test]
    fn the_entity_templates_keep_the_order_of_the_document() {
        let document = document(vec![
            ("station", entity("Station", "urn:ngsi-ld:Station:{{ code }}")),
            ("alert", entity("Alert", "urn:ngsi-ld:Alert:{{ code }}")),
            ("parking", entity("Parking", "urn:ngsi-ld:Parking:{{ code }}")),
        ]);

        let mapping = compile(&document).unwrap();

        assert_eq!(labels(mapping.entities().iter()), ["station", "alert", "parking"]);
        assert_eq!(
            mapping.entities().iter().map(|template| template.entity_type().to_string()).collect::<Vec<_>>(),
            ["Station", "Alert", "Parking"]
        );
    }

    #[test]
    fn own_entities_leave_out_the_templates_a_relationship_declares_keeping_order() {
        let document = document(vec![
            ("station", entity("Station", "urn:ngsi-ld:Station:{{ code }}")),
            ("owner", declared_by("station", &entity("Owner", "urn:ngsi-ld:Owner:{{ owner }}"))),
            ("parking", entity("Parking", "urn:ngsi-ld:Parking:{{ code }}")),
        ]);

        let mapping = compile(&document).unwrap();

        assert_eq!(labels(mapping.entities().iter()), ["station", "owner", "parking"]);
        assert_eq!(labels(mapping.own_entities()), ["station", "parking"]);
    }

    #[test]
    fn what_a_declarer_s_gate_reads_is_added_to_the_template_declaring_the_relationship_and_what_its_each_list_reads_is_not() {
        let document = document(vec![
            ("station", entity("Station", "urn:ngsi-ld:Station:{{ code }}")),
            ("owner", declared_by("station", &entity("Owner", "urn:ngsi-ld:Owner:{{ owner }}"))),
        ]);

        let mapping = compile(&document).unwrap();

        assert_eq!(mapping.entities()[0].source_reads(), &keys(&["code", "gate"]));
        assert_eq!(mapping.entities()[1].source_reads(), &keys(&["owner"]));
    }

    #[test]
    fn a_declarer_naming_no_entity_template_of_the_document_lends_its_reads_to_none() {
        let document = document(vec![
            ("station", entity("Station", "urn:ngsi-ld:Station:{{ code }}")),
            ("owner", declared_by("missing", &entity("Owner", "urn:ngsi-ld:Owner:{{ owner }}"))),
        ]);

        let mapping = compile(&document).unwrap();

        assert_eq!(mapping.entities()[0].source_reads(), &keys(&["code"]));
    }

    #[test]
    fn a_declarer_declared_before_the_template_holding_its_relationship_still_lends_its_reads() {
        let document = document(vec![
            ("owner", declared_by("station", &entity("Owner", "urn:ngsi-ld:Owner:{{ owner }}"))),
            ("station", entity("Station", "urn:ngsi-ld:Station:{{ code }}")),
        ]);

        let mapping = compile(&document).unwrap();

        assert_eq!(mapping.entities()[1].source_reads(), &keys(&["code", "gate"]));
    }

    #[test]
    fn a_mapping_is_temporal_when_any_entity_template_ranks_its_records_by_an_observed_at() {
        let still = document(vec![("station", entity("Station", "urn:ngsi-ld:Station:{{ code }}"))]);
        let mixed = document(vec![
            ("station", entity("Station", "urn:ngsi-ld:Station:{{ code }}")),
            ("sensor", observed_entity()),
        ]);

        let still = compile(&still).unwrap();
        let mixed = compile(&mixed).unwrap();

        assert!(!still.is_temporal());
        assert!(mixed.is_temporal());
        assert_eq!(
            mixed.entities().iter().map(|template| template.is_temporal()).collect::<Vec<_>>(),
            [false, true]
        );
    }

    #[test]
    fn an_observed_at_of_a_declared_entity_does_not_make_the_mapping_temporal() {
        let document = document(vec![
            ("station", entity("Station", "urn:ngsi-ld:Station:{{ code }}")),
            ("sensor", declared_by("station", &observed_entity())),
        ]);

        assert!(!compile(&document).unwrap().is_temporal());
    }

    #[test]
    fn the_first_entity_template_that_cannot_be_compiled_is_refused_naming_the_document() {
        let document = document(vec![
            ("station", entity("Station", "urn:ngsi-ld:Station:{{ code }}")),
            (
                "alert",
                EntityTemplate::builder()
                    .id(UriTemplate::new(UriForm::Whole(source("{{ first | upper ")), NAMESPACES))
                    .entity_type(EntityTypes::from(name("Alert")))
                    .build(),
            ),
            (
                "parking",
                EntityTemplate::builder()
                    .id(UriTemplate::new(UriForm::Whole(source("{{ second | upper ")), NAMESPACES))
                    .entity_type(EntityTypes::from(name("Parking")))
                    .build(),
            ),
        ]);

        let Some(MappingError::UncompilableTemplate { location, source: cause }) = compile(&document).err() else {
            panic!("expected an uncompilable template");
        };

        assert_eq!(
            *location,
            TemplateLocation::in_entity(Arc::from(Path::new("sensor.json5")), Arc::new(label("alert")), TemplateSite::Id)
        );
        assert_eq!(cause.template(), &source("{{ first | upper "));
    }
}
