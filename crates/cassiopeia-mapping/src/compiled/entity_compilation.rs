use crate::{
    compiled::{
        compiled_entity_template::CompiledEntityTemplate,
        compiled_scope::{CompiledScope, CompiledScopeTemplate},
        declaration_compilation::DeclarationCompiler,
    },
    declaration_root::DeclarationRoot,
    document::{
        attribute_declaration::AttributeDeclaration,
        each_declaration::EachDeclaration,
        entity_label::EntityLabel,
        entity_template::EntityTemplate,
        scope_declaration::ScopeDeclaration,
        template_form::{Compiled, Written},
        v4_declarer::V4Declarer,
    },
    error::{MappingError, Result},
    observation_plan::ObservationPlan,
    source_reads::SourceReads,
    template::{CompiledTemplate, runner::TemplateRunner, template_namespaces::TemplateNamespaces, template_origin::TemplateOrigin},
    template_location::TemplateLocation,
    template_site::TemplateSite,
};
use cassiopeia_ngsi_ld::{
    entity::{attribute_path::AttributePath, scope::ScopeBuf},
    typing::Typing,
};
use std::{path::Path, sync::Arc};

/// One entity template compiled, and what its declaring relationship reads on its behalf, which
/// counts among the reads of the template declaring that relationship.
pub(crate) struct EntityCompilation {
    /// The compiled entity template.
    pub(crate) template: CompiledEntityTemplate,
    /// What the gate of a mapping format v4 synthetic entity reads: the source of the declaring
    /// relationship, a field of the declaring entity's record.
    pub(crate) declarer_reads: SourceReads,
}

/// Compiles the entity template `template`, labelled `label`, of the document at `document`, whose
/// author's templates read `namespaces`.
///
/// The `observedAt` templates are compiled first, then the `id`, the `scope`, the `expiresAt` and the
/// attributes in declaration order, so the first template that cannot be compiled is the one
/// reported. A mapping format v4 synthetic entity is never ranked, so no `observedAt` of its own
/// makes it temporal.
///
/// # Errors
/// Returns [`MappingError::UncompilableTemplate`] naming the first declaration holding a template
/// that cannot be compiled, and [`MappingError::UnwritableScope`] for a literal scope no entity can
/// carry.
pub(crate) fn compile_entity(
    label: &EntityLabel,
    template: &EntityTemplate,
    namespaces: TemplateNamespaces,
    document: &Arc<Path>,
    runner: &mut TemplateRunner,
) -> Result<EntityCompilation> {
    // A mapping format v5 document names every declaration by the label of its entity template and
    // the entity's identifier by its own key; a mapping format v4 one has one entity template whose
    // identifier is its identity.
    let (entity, id_site) = match namespaces {
        TemplateNamespaces::V4 => (None, TemplateSite::EntityName),
        // Every location of the entity template shares one copy of its label.
        TemplateNamespaces::Entities => (Some(Arc::new(label.clone())), TemplateSite::Id),
    };
    let observation_plan = if template.declarer().is_some() {
        ObservationPlan::default()
    } else {
        let location = TemplateLocation {
            root: DeclarationRoot::new(Arc::clone(document), entity.as_ref().map(Arc::clone)),
            site: TemplateSite::ObservedAt,
        };
        ObservationPlan::of_declarations(template.attributes(), namespaces, &location, runner)?
    };

    let mut compiler = DeclarationCompiler::new(runner, Arc::clone(document), entity.as_ref().map(Arc::clone), namespaces);
    let id = compiler.rendered_on_expansion(|compiler| compiler.uri(template.id(), id_site))?;
    let scope = compiler.rendered_on_expansion(|compiler| template.scope().as_ref().map(|scope| compile_scope(compiler, scope)).transpose())?;
    let expires_at = compiler.rendered_on_expansion(|compiler| {
        template
            .expires_at()
            .as_ref()
            .map(|expires_at| compiler.template(expires_at, TemplateSite::ExpiresAt))
            .transpose()
    })?;
    let attributes = compiler.attributes(template.attributes())?;
    let (source_reads, binding_reads) = compiler.into_reads();

    let mut declaring = DeclarationCompiler::new(runner, Arc::clone(document), entity, namespaces);
    let declared_at = declarer_site(template.declarer().as_ref());
    // The `each` list of a mapping format v4 synthetic entity reads the tokens of the
    // `ListRelationship` declaring it, whose objects the records of the declaring entity join, so no
    // field it reads is a disagreement between them; what a v5 `each` reads is never lent.
    let each = template
        .each()
        .as_ref()
        .map(|each| declaring.joined_on_expansion(|compiler| compile_each(compiler, each, &declared_at)))
        .transpose()?;
    let declarer = template
        .declarer()
        .as_ref()
        .map(|declarer| compile_declarer(&mut declaring, declarer, &declared_at))
        .transpose()?;
    // The `each` list and the gate are rendered while the record is expanded, so what they read of
    // `ids` and `item` never travels with it.
    let (declarer_reads, _) = declaring.into_reads();

    let has_nested_relationships = template
        .attributes()
        .values()
        .any(|instances| instances.declarations().iter().any(AttributeDeclaration::declares_nested_relationship));

    Ok(EntityCompilation {
        template: CompiledEntityTemplate::builder()
            // The compiled model owns its label, types and data models, held apart from the
            // document; the models are shared, so theirs is a reference count bump.
            .label(label.clone())
            .id(id)
            .typing(Arc::new(Typing::new(template.entity_type().clone(), template.data_models().clone())))
            .scope(scope)
            .expires_at(expires_at)
            .each(each)
            .declarer(declarer)
            .attributes(attributes)
            .observation_plan(observation_plan)
            .source_reads(source_reads)
            .binding_reads(binding_reads)
            .has_nested_relationships(has_nested_relationships)
            .build(),
        declarer_reads,
    })
}

/// Where the templates a declaring relationship holds on behalf of an entity template are reported:
/// at that relationship, or, for a template no relationship declares, at its `each`.
fn declarer_site(declarer: Option<&V4Declarer<Written>>) -> TemplateSite {
    match declarer {
        // The site owns the relationship's name, held apart from the document it was compiled from.
        Some(declarer) => TemplateSite::Attribute(AttributePath::top_level(declarer.relationship().clone())),
        None => TemplateSite::Each,
    }
}

/// Compiles a `scope`, refusing a literal that no written entity can carry.
fn compile_scope(compiler: &mut DeclarationCompiler<'_>, scope: &ScopeDeclaration) -> Result<CompiledScope> {
    Ok(CompiledScope::new(scope.templates().try_mapped_ref(|source| {
        let scope_template = compiler.template(source, TemplateSite::Scope)?;
        refuse_unwritable_literal(compiler, &scope_template)?;
        // The compiled scope keeps the template as written, held apart from the document.
        let origin = TemplateOrigin::new(source.clone(), compiler.location(TemplateSite::Scope));
        Ok::<_, MappingError>(CompiledScopeTemplate::new(origin, scope_template))
    })?))
}

/// Refuses a literal scope that is no scope of a written entity: one that breaks the scope syntax,
/// or the NGSI-LD Null, which ETSI GS CIM 009 v1.9.1 clause 4.18 admits only to delete a scope. An
/// empty literal names no scope and is kept.
fn refuse_unwritable_literal(declarations: &DeclarationCompiler<'_>, scope_template: &CompiledTemplate) -> Result<()> {
    match scope_template {
        CompiledTemplate::Static(literal) if !literal.is_empty() => {
            ScopeBuf::for_written_entity(literal)
                .map(|_| ())
                .map_err(|source| MappingError::UnwritableScope {
                    location: Box::new(declarations.location(TemplateSite::Scope)),
                    source,
                })
        }
        CompiledTemplate::Static(_)
        | CompiledTemplate::Simple { .. }
        | CompiledTemplate::Composite { .. }
        | CompiledTemplate::Expression(_)
        | CompiledTemplate::Complex(_) => Ok(()),
    }
}

/// Compiles an `each` list, reported at `site`.
fn compile_each(compiler: &mut DeclarationCompiler<'_>, each: &EachDeclaration<Written>, site: &TemplateSite) -> Result<EachDeclaration<Compiled>> {
    Ok(EachDeclaration::new(compiler.item_source(each.items(), site)?, each.binding()))
}

/// Compiles the gate of a mapping format v4 synthetic entity's declaring relationship, reported at
/// `site`.
fn compile_declarer(compiler: &mut DeclarationCompiler<'_>, declarer: &V4Declarer<Written>, site: &TemplateSite) -> Result<V4Declarer<Compiled>> {
    // The site names every template compiled here, so each compilation takes its own copy.
    let gate = declarer.gate().as_ref().map(|gate| compiler.uri(gate, site.clone())).transpose()?;
    // The compiled declarer owns its names, held apart from the document it was compiled from.
    Ok(V4Declarer::new(declarer.entity().clone(), declarer.relationship().clone(), gate))
}

#[cfg(test)]
mod tests {
    use crate::{
        compilation_fixture::{
            BROKEN,
            NAMESPACES,
            broken_uri,
            document,
            entity_compiled,
            entity_compiled_uri,
            entity_location,
            keys,
            label,
            name,
            single,
            source,
            text,
            uri_template,
            written,
        },
        compiled::{
            compiled_scope::{CompiledScope, CompiledScopeTemplate},
            entity_compilation::{EntityCompilation, compile_entity},
        },
        document::{
            attribute_declaration::{AttributeDeclaration, SubAttributes},
            attribute_instances::AttributeInstances,
            each_declaration::EachDeclaration,
            entity_template::EntityTemplate,
            item_binding::ItemBinding,
            item_source::ItemSource,
            list_relationship_declaration::ListRelationshipDeclaration,
            object_list_declaration::ObjectListDeclaration,
            property_declaration::{PropertyDeclaration, PropertyValue},
            qualifiers::{QualifierDeclaration, Qualifiers},
            relationship_declaration::RelationshipDeclaration,
            relationship_objects::RelationshipObjects,
            scope_declaration::ScopeDeclaration,
            structured_value::StructuredValue,
            template_form::{Compiled, Written},
            v4_declarer::V4Declarer,
            value_declaration::ValueDeclaration,
        },
        error::{MappingError, Result},
        source_reads::SourceReads,
        template::{CompiledTemplate, runner::TemplateRunner, template_origin::TemplateOrigin, uri::uri_template::UriTemplate},
        template_site::TemplateSite,
    };
    use cassiopeia_geometry::policy::GeometryPolicy;
    use cassiopeia_ngsi_ld::{
        data_models::DataModels,
        entity::{attribute_path::AttributePath, entity_types::EntityTypes, error::NgsiLdError, name::NameBuf},
        qualified_data_model::QualifiedDataModel,
    };
    use indexmap::IndexMap;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::str::FromStr;
    use vec1::{Vec1, vec1};

    fn entity_type() -> EntityTypes {
        EntityTypes::from(name("Sensor"))
    }

    fn data_models() -> DataModels {
        DataModels::from(vec1![
            QualifiedDataModel::from_str("dataModel.Device/Sensor").unwrap(),
            QualifiedDataModel::from_str("dataModel.OCF/Sensor").unwrap(),
        ])
    }

    /// The site of the top-level attribute `root`, below which `sub_attributes` lead to the declaration.
    fn attribute_site(root: &str, sub_attributes: &[&str]) -> TemplateSite {
        TemplateSite::Attribute(AttributePath::new(name(root), sub_attributes.iter().map(|sub| name(sub)).collect(), Vec::new()))
    }

    /// A `Property` reading `value`, observed at `observed` when given, carrying `sub_attributes`.
    fn property_of(
        value: ValueDeclaration<Written>,
        observed: Option<ValueDeclaration<Written>>,
        sub_attributes: SubAttributes<Written>,
    ) -> AttributeDeclaration<Written> {
        AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(PropertyValue::new(value, text(), GeometryPolicy::default()))
                .qualifiers(Qualifiers::new(None, observed.map(|value| QualifierDeclaration::new(value, text())), None))
                .sub_attributes(sub_attributes)
                .build(),
        )
    }

    fn property(template: &str) -> AttributeDeclaration<Written> {
        property_of(written(template), None, SubAttributes::default())
    }

    /// A `Property` reading `{{ t }}`, observed at `observed`.
    fn observed_property(observed: &str) -> AttributeDeclaration<Written> {
        property_of(written("{{ t }}"), Some(written(observed)), SubAttributes::default())
    }

    fn relationship() -> AttributeDeclaration<Written> {
        AttributeDeclaration::Relationship(
            RelationshipDeclaration::builder()
                .object(RelationshipObjects::One(uri_template("urn:ngsi-ld:O:{{ o }}")))
                .build(),
        )
    }

    fn list_relationship() -> AttributeDeclaration<Written> {
        AttributeDeclaration::ListRelationship(
            ListRelationshipDeclaration::builder()
                .object_list(ObjectListDeclaration::Template(uri_template("{{ os }}")))
                .build(),
        )
    }

    /// A `Property` whose only sub-attribute is `sub`.
    fn holding(sub: AttributeDeclaration<Written>) -> AttributeDeclaration<Written> {
        property_of(
            written("{{ t }}"),
            None,
            SubAttributes::from_iter([(name("nested"), AttributeInstances::Single(Box::new(sub)))]),
        )
    }

    /// The compiled form of `single(property(template))` declared at `site`.
    fn compiled_property(template: &str, site: TemplateSite) -> AttributeInstances<Compiled> {
        AttributeInstances::Single(Box::new(AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(PropertyValue::new(
                    ValueDeclaration::Structured(StructuredValue::Template(entity_compiled(template, site))),
                    text(),
                    GeometryPolicy::default(),
                ))
                .build(),
        )))
    }

    fn entity_with(attributes: Vec<(&str, AttributeInstances<Written>)>) -> EntityTemplate {
        EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
            .entity_type(entity_type())
            .data_models(data_models())
            .attributes(
                attributes
                    .into_iter()
                    .map(|(attribute, instances)| (name(attribute), instances))
                    .collect::<IndexMap<_, _>>(),
            )
            .build()
    }

    fn minimal() -> EntityTemplate {
        entity_with(Vec::new())
    }

    fn compile(template: &EntityTemplate) -> Result<EntityCompilation> {
        compile_entity(&label("sensor"), template, NAMESPACES, &document(), &mut TemplateRunner::new())
    }

    /// Asserts that compiling `template` is refused for the broken template declared at `site`.
    fn assert_refused_at(template: &EntityTemplate, site: TemplateSite) {
        let Some(MappingError::UncompilableTemplate { location, source: cause }) = compile(template).err() else {
            panic!("expected an uncompilable template");
        };

        assert_eq!(*location, entity_location(site));
        assert_eq!(cause.template(), &source(BROKEN));
    }

    fn declarer(gate: Option<UriTemplate>) -> V4Declarer<Written> {
        V4Declarer::new(label("station"), name("hasOwner"), gate)
    }

    fn each(template: &str) -> EachDeclaration<Written> {
        EachDeclaration::new(ItemSource::V4Tokens(vec1![source(template)]), ItemBinding::PositionalRecord)
    }

    fn scope(templates: &[&str]) -> ScopeDeclaration {
        ScopeDeclaration::new(Vec1::try_from_vec(templates.iter().map(|template| source(template)).collect()).unwrap())
    }

    #[test]
    fn an_entity_template_compiles_its_id_and_keeps_its_label_and_data_models() {
        let compilation = compile(&minimal()).unwrap();
        let template = compilation.template;

        assert_eq!(template.label(), &label("sensor"));
        assert_eq!(template.data_models(), &data_models());
        assert_eq!(template.entity_type(), &entity_type());
        assert_eq!(template.id(), &entity_compiled_uri("urn:ngsi-ld:Sensor:{{ code }}", TemplateSite::Id));
        assert_eq!(template.scope(), &None);
        assert_eq!(template.expires_at(), &None);
        assert_eq!(template.each(), &None);
        assert_eq!(template.declarer(), &None);
        assert!(template.attributes().is_empty());
        assert_eq!(template.source_reads(), &keys(&["code"]));
        assert_eq!(compilation.declarer_reads, SourceReads::nothing());
    }

    /// The scope template `text` as written, declared in the entity template `sensor`.
    fn scope_origin(text: &str) -> TemplateOrigin {
        TemplateOrigin::new(source(text), entity_location(TemplateSite::Scope))
    }

    #[test]
    fn a_scope_compiles_every_template_beside_the_template_as_written_and_where_it_is_declared() {
        let template = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
            .entity_type(entity_type())
            .scope(Some(scope(&["/Madrid", "{{ district }}"])))
            .build();

        let compilation = compile(&template).unwrap();

        assert_eq!(
            compilation.template.scope(),
            &Some(CompiledScope::new(vec1![
                CompiledScopeTemplate::new(scope_origin("/Madrid"), CompiledTemplate::Static("/Madrid".to_owned())),
                CompiledScopeTemplate::new(scope_origin("{{ district }}"), entity_compiled("{{ district }}", TemplateSite::Scope)),
            ]))
        );
        assert_eq!(compilation.template.source_reads(), &keys(&["code", "district"]));
    }

    #[test]
    fn an_expires_at_template_compiles_at_its_own_site_and_reads_into_the_template() {
        let template = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
            .entity_type(entity_type())
            .expires_at(Some(source("{{ valid_until }}")))
            .build();

        let compilation = compile(&template).unwrap();

        assert_eq!(
            compilation.template.expires_at(),
            &Some(entity_compiled("{{ valid_until }}", TemplateSite::ExpiresAt))
        );
        assert_eq!(compilation.template.source_reads(), &keys(&["code", "valid_until"]));
    }

    #[test]
    fn an_each_list_compiles_at_the_each_site_and_its_reads_are_neither_the_templates_nor_lent() {
        let template = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
            .entity_type(entity_type())
            .each(Some(each("{{ tags }}")))
            .build();

        let compilation = compile(&template).unwrap();

        assert_eq!(
            compilation.template.each(),
            &Some(EachDeclaration::new(
                ItemSource::V4Tokens(vec1![entity_compiled("{{ tags }}", TemplateSite::Each)]),
                ItemBinding::PositionalRecord
            ))
        );
        assert_eq!(compilation.template.source_reads(), &keys(&["code"]));
        assert_eq!(compilation.declarer_reads, SourceReads::nothing());
    }

    #[test]
    fn a_declarer_compiles_its_gate_and_its_each_list_at_the_declaring_relationship() {
        let template = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Owner:{{ owner }}"))
            .entity_type(entity_type())
            .each(Some(each("{{ tags }}")))
            .declarer(Some(declarer(Some(uri_template("urn:ngsi-ld:Owner:{{ gate }}")))))
            .build();

        let compilation = compile(&template).unwrap();

        let has_owner = attribute_site("hasOwner", &[]);
        assert_eq!(
            compilation.template.declarer(),
            &Some(V4Declarer::<Compiled>::new(
                label("station"),
                name("hasOwner"),
                Some(entity_compiled_uri("urn:ngsi-ld:Owner:{{ gate }}", has_owner.clone()))
            ))
        );
        assert_eq!(
            compilation.template.each(),
            &Some(EachDeclaration::new(
                ItemSource::V4Tokens(vec1![entity_compiled("{{ tags }}", has_owner)]),
                ItemBinding::PositionalRecord
            ))
        );
        assert_eq!(compilation.template.source_reads(), &keys(&["owner"]));
        assert_eq!(compilation.declarer_reads, keys(&["gate"]));
    }

    #[test]
    fn a_declarer_without_a_gate_compiles_to_one_without_a_gate() {
        let template = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Owner:{{ owner }}"))
            .entity_type(entity_type())
            .declarer(Some(declarer(None)))
            .build();

        let compilation = compile(&template).unwrap();

        assert_eq!(
            compilation.template.declarer(),
            &Some(V4Declarer::<Compiled>::new(label("station"), name("hasOwner"), None))
        );
        assert_eq!(compilation.declarer_reads, SourceReads::nothing());
    }

    #[test]
    fn the_attributes_are_compiled_in_declaration_order_each_at_its_own_site() {
        let template = entity_with(vec![("temperature", single(property("{{ t }}"))), ("humidity", single(property("{{ h }}")))]);

        let compilation = compile(&template).unwrap();

        let attributes = compilation.template.attributes();
        assert_eq!(
            attributes.keys().map(NameBuf::to_string).collect::<Vec<_>>(),
            vec!["temperature".to_owned(), "humidity".to_owned()]
        );
        assert_eq!(
            attributes.get("temperature"),
            Some(&compiled_property("{{ t }}", attribute_site("temperature", &[])))
        );
        assert_eq!(attributes.get("humidity"), Some(&compiled_property("{{ h }}", attribute_site("humidity", &[]))));
        assert_eq!(compilation.template.source_reads(), &keys(&["code", "h", "t"]));
    }

    #[test]
    fn an_entity_declaring_no_observed_at_is_not_temporal() {
        let compilation = compile(&entity_with(vec![("temperature", single(property("{{ t }}")))])).unwrap();

        assert!(!compilation.template.is_temporal());
        assert!(compilation.template.observation_plan().templates().is_empty());
    }

    #[test]
    fn an_observed_at_qualifier_makes_a_plan_of_one_template_compiled_at_the_observed_at_site() {
        let compilation = compile(&entity_with(vec![("temperature", single(observed_property("{{ at }}")))])).unwrap();

        let plan = compilation.template.observation_plan();
        assert!(compilation.template.is_temporal());
        assert_eq!(plan.templates().len(), 1);
        assert_eq!(plan.templates()[0].source(), &source("{{ at }}"));
        assert_eq!(plan.templates()[0].compiled(), &entity_compiled("{{ at }}", TemplateSite::ObservedAt));
        assert_eq!(plan.templates()[0].attributes(), [name("temperature")].as_slice());
        assert_eq!(plan.slot_templates(), []);
    }

    #[test]
    fn an_observed_at_of_a_sub_attribute_belongs_to_the_top_level_attribute_holding_it() {
        let accuracy = observed_property("{{ at }}");
        let template = entity_with(vec![(
            "temperature",
            single(property_of(
                written("{{ t }}"),
                None,
                SubAttributes::from_iter([(name("accuracy"), AttributeInstances::Single(Box::new(accuracy)))]),
            )),
        )]);

        let compilation = compile(&template).unwrap();

        assert!(compilation.template.is_temporal());
        assert_eq!(
            compilation.template.observation_plan().templates()[0].attributes(),
            [name("temperature")].as_slice()
        );
    }

    #[test]
    fn a_literal_observed_at_is_read_as_the_json_text_of_the_literal() {
        let epoch = property_of(
            written("{{ t }}"),
            Some(ValueDeclaration::Structured(StructuredValue::Literal(json!(1_700_000_000)))),
            SubAttributes::default(),
        );

        let compilation = compile(&entity_with(vec![("temperature", single(epoch))])).unwrap();

        assert_eq!(compilation.template.observation_plan().templates()[0].source(), &source("1700000000"));
    }

    #[test]
    fn an_observed_at_built_member_by_member_declares_no_template() {
        let members = ValueDeclaration::Members(IndexMap::new());
        let built = property_of(written("{{ t }}"), Some(members), SubAttributes::default());

        let compilation = compile(&entity_with(vec![("temperature", single(built))])).unwrap();

        assert!(!compilation.template.is_temporal());
    }

    #[test]
    fn two_attributes_observed_by_the_same_template_share_one_template_and_no_slots() {
        let compilation = compile(&entity_with(vec![
            ("temperature", single(observed_property("{{ at }}"))),
            ("humidity", single(observed_property("{{ at }}"))),
        ]))
        .unwrap();

        let plan = compilation.template.observation_plan();
        assert_eq!(plan.templates().len(), 1);
        assert_eq!(plan.templates()[0].attributes(), [name("temperature"), name("humidity")].as_slice());
        assert_eq!(plan.slot_templates(), []);
    }

    #[test]
    fn two_attributes_observed_by_different_templates_rank_by_a_slot_each() {
        let compilation = compile(&entity_with(vec![
            ("temperature", single(observed_property("{{ at }}"))),
            ("humidity", single(observed_property("{{ measured }}"))),
        ]))
        .unwrap();

        let plan = compilation.template.observation_plan();
        assert_eq!(plan.templates().len(), 2);
        assert_eq!(plan.slot_templates().len(), 2);
        assert!(plan.slots_of(0).is_some());
        assert!(plan.slots_of(1).is_some());
    }

    #[test]
    fn an_entity_with_a_declarer_is_never_ranked_even_when_an_attribute_declares_an_observed_at() {
        let attributes = IndexMap::from_iter([(name("temperature"), single(observed_property("{{ at }}")))]);
        let template = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Owner:{{ owner }}"))
            .entity_type(entity_type())
            .declarer(Some(declarer(None)))
            .attributes(attributes)
            .build();

        let compilation = compile(&template).unwrap();

        assert!(!compilation.template.is_temporal());
        assert!(compilation.template.observation_plan().templates().is_empty());
    }

    #[test]
    fn a_relationship_sub_attribute_makes_the_template_declare_nested_relationships() {
        for sub in [relationship(), list_relationship()] {
            let compilation = compile(&entity_with(vec![("temperature", single(holding(sub)))])).unwrap();

            assert!(compilation.template.has_nested_relationships());
        }
    }

    #[test]
    fn a_relationship_sub_attribute_two_levels_down_makes_the_template_declare_nested_relationships() {
        let compilation = compile(&entity_with(vec![("temperature", single(holding(holding(relationship()))))])).unwrap();

        assert!(compilation.template.has_nested_relationships());
    }

    #[test]
    fn a_relationship_sub_attribute_of_a_later_instance_makes_the_template_declare_nested_relationships() {
        let instances = AttributeInstances::Multiple(vec1![property("{{ a }}"), holding(relationship())]);

        let compilation = compile(&entity_with(vec![("temperature", instances)])).unwrap();

        assert!(compilation.template.has_nested_relationships());
    }

    #[test]
    fn top_level_relationships_and_property_sub_attributes_declare_no_nested_relationships() {
        let compilation = compile(&entity_with(vec![
            ("owner", single(relationship())),
            ("owners", single(list_relationship())),
            ("temperature", single(holding(holding(property("{{ a }}"))))),
        ]))
        .unwrap();

        assert!(!compilation.template.has_nested_relationships());
    }

    #[test]
    fn an_id_that_cannot_be_compiled_is_refused_at_the_id_site() {
        let template = EntityTemplate::builder().id(broken_uri()).entity_type(entity_type()).build();

        assert_refused_at(&template, TemplateSite::Id);
    }

    #[test]
    fn a_scope_template_that_cannot_be_compiled_is_refused_at_the_scope_site() {
        let template = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
            .entity_type(entity_type())
            .scope(Some(scope(&["/Madrid", BROKEN])))
            .build();

        assert_refused_at(&template, TemplateSite::Scope);
    }

    #[test]
    fn an_expires_at_that_cannot_be_compiled_is_refused_at_the_expires_at_site() {
        let template = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
            .entity_type(entity_type())
            .expires_at(Some(source(BROKEN)))
            .build();

        assert_refused_at(&template, TemplateSite::ExpiresAt);
    }

    #[test]
    fn an_attribute_that_cannot_be_compiled_is_refused_at_the_attribute_site() {
        let template = entity_with(vec![("temperature", single(property("{{ t }}"))), ("humidity", single(property(BROKEN)))]);

        assert_refused_at(&template, attribute_site("humidity", &[]));
    }

    #[test]
    fn an_each_list_that_cannot_be_compiled_is_refused_at_the_each_site() {
        let template = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
            .entity_type(entity_type())
            .each(Some(each(BROKEN)))
            .build();

        assert_refused_at(&template, TemplateSite::Each);
    }

    #[test]
    fn an_each_list_or_gate_of_a_declarer_that_cannot_be_compiled_is_refused_at_the_declaring_relationship() {
        let broken_each = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Owner:{{ owner }}"))
            .entity_type(entity_type())
            .each(Some(each(BROKEN)))
            .declarer(Some(declarer(None)))
            .build();
        let broken_gate = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Owner:{{ owner }}"))
            .entity_type(entity_type())
            .declarer(Some(declarer(Some(broken_uri()))))
            .build();

        assert_refused_at(&broken_each, attribute_site("hasOwner", &[]));
        assert_refused_at(&broken_gate, attribute_site("hasOwner", &[]));
    }

    #[test]
    fn an_observed_at_that_cannot_be_compiled_is_refused_at_the_observed_at_site_before_the_id() {
        let template = EntityTemplate::builder()
            .id(broken_uri())
            .entity_type(entity_type())
            .attributes(IndexMap::from_iter([(name("temperature"), single(observed_property(BROKEN)))]))
            .build();

        assert_refused_at(&template, TemplateSite::ObservedAt);
    }

    #[test]
    fn an_observed_at_of_an_entity_with_a_declarer_is_refused_at_its_attribute_not_at_the_observed_at_site() {
        let template = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Owner:{{ owner }}"))
            .entity_type(entity_type())
            .declarer(Some(declarer(None)))
            .attributes(IndexMap::from_iter([(name("temperature"), single(observed_property(BROKEN)))]))
            .build();

        assert_refused_at(&template, attribute_site("temperature", &["observedAt"]));
    }

    #[test]
    fn an_id_is_refused_before_a_scope_a_scope_before_an_expires_at_and_an_expires_at_before_an_attribute() {
        let attributes = IndexMap::from_iter([(name("temperature"), single(property(BROKEN)))]);
        let id_and_scope = EntityTemplate::builder()
            .id(broken_uri())
            .entity_type(entity_type())
            .scope(Some(scope(&[BROKEN])))
            .build();
        let scope_and_expires_at = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
            .entity_type(entity_type())
            .scope(Some(scope(&[BROKEN])))
            .expires_at(Some(source(BROKEN)))
            .build();
        let expires_at_and_attribute = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
            .entity_type(entity_type())
            .expires_at(Some(source(BROKEN)))
            .attributes(attributes.clone())
            .build();
        let attribute_and_each = EntityTemplate::builder()
            .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
            .entity_type(entity_type())
            .each(Some(each(BROKEN)))
            .attributes(attributes)
            .build();

        assert_refused_at(&id_and_scope, TemplateSite::Id);
        assert_refused_at(&scope_and_expires_at, TemplateSite::Scope);
        assert_refused_at(&expires_at_and_attribute, TemplateSite::ExpiresAt);
        assert_refused_at(&attribute_and_each, attribute_site("temperature", &[]));
    }

    #[test]
    fn a_literal_scope_that_is_no_legal_scope_is_refused_as_unwritable_at_the_scope_site() {
        for literal in ["/Madrid-Centro", "Madrid//Gardens", "urn:ngsi-ld:null"] {
            let template = EntityTemplate::builder()
                .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
                .entity_type(entity_type())
                .scope(Some(scope(&["/Madrid", literal])))
                .build();

            let Some(MappingError::UnwritableScope { location, source }) = compile(&template).err() else {
                panic!("expected an unwritable scope for {literal}");
            };

            assert_eq!(*location, entity_location(TemplateSite::Scope), "{literal}");
            assert!(
                matches!(source, NgsiLdError::NullScope | NgsiLdError::InvalidScope { .. }),
                "{literal}: {source:?}"
            );
        }
    }

    #[test]
    fn the_ngsi_ld_null_is_refused_as_a_scope_for_the_null_scope_reason_and_a_malformed_one_as_invalid() {
        let refused = |literal: &str| {
            let template = EntityTemplate::builder()
                .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
                .entity_type(entity_type())
                .scope(Some(scope(&[literal])))
                .build();
            let Some(MappingError::UnwritableScope { source, .. }) = compile(&template).err() else {
                panic!("expected an unwritable scope for {literal}");
            };
            source
        };

        assert!(matches!(refused("urn:ngsi-ld:null"), NgsiLdError::NullScope));
        assert!(matches!(refused("/Madrid-Centro"), NgsiLdError::InvalidScope { .. }));
    }

    #[test]
    fn a_legal_empty_or_templated_scope_is_accepted() {
        for literal in ["/Madrid/Gardens", "Madrid", "", "/Madrid-{{ district }}", "{{ scope }}"] {
            let template = EntityTemplate::builder()
                .id(uri_template("urn:ngsi-ld:Sensor:{{ code }}"))
                .entity_type(entity_type())
                .scope(Some(scope(&[literal])))
                .build();

            let compilation = compile(&template).unwrap_or_else(|error| panic!("{literal} refused: {error}"));

            assert_eq!(compilation.template.scope().as_ref().map(|scope| scope.templates().len()), Some(1), "{literal}");
        }
    }
}
