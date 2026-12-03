use crate::{
    declaration_root::DeclarationRoot,
    declaration_trail::{DeclarationTrail, Nesting},
    document::{
        attribute_declaration::{AttributeDeclaration, SubAttributes},
        attribute_instances::AttributeInstances,
        entity_label::EntityLabel,
        geo_property_declaration::GeoPropertyDeclaration,
        item_source::ItemSource,
        json_property_declaration::JsonPropertyDeclaration,
        language_property_declaration::LanguagePropertyDeclaration,
        list_property_declaration::ListPropertyDeclaration,
        list_relationship_declaration::ListRelationshipDeclaration,
        object_list_declaration::ObjectListDeclaration,
        property_declaration::PropertyDeclaration,
        relationship_declaration::RelationshipDeclaration,
        relationship_objects::RelationshipObjects,
        template_form::{Compiled, Written},
        vocab_property_declaration::VocabPropertyDeclaration,
    },
    error::{MappingError, Result},
    source_reads::SourceReads,
    template::{
        CompiledTemplate,
        TemplateSource,
        binding_reads::BindingReads,
        runner::TemplateRunner,
        template_namespaces::TemplateNamespaces,
        uri::{compiled_uri_template::CompiledUriTemplate, uri_template::UriTemplate},
    },
    template_location::TemplateLocation,
    template_site::TemplateSite,
};
use cassiopeia_ngsi_ld::entity::{attribute_qualifier::AttributeQualifier, name::NameBuf};
use indexmap::IndexMap;
use std::{mem, path::Path, sync::Arc};

/// Compiles the templates of one entity template, each at the declaration that holds it, and
/// gathers the top-level source keys they read.
pub(crate) struct DeclarationCompiler<'r> {
    /// The runner every template is compiled with.
    runner: &'r mut TemplateRunner,
    /// The mapping document, which a compile error names.
    document: Arc<Path>,
    /// The entity template of a mapping format v5 document the templates are declared in, which a
    /// compile error names too.
    entity: Option<Arc<EntityLabel>>,
    /// The namespaces of every template the document's author wrote.
    namespaces: TemplateNamespaces,
    /// The source keys the templates compiled so far read.
    reads: SourceReads,
    /// What the templates compiled so far that are resolved once the entity's records are merged
    /// read of `ids` and `item`.
    bindings: BindingReads,
    /// Whose item the templates being compiled read as `item`.
    item: ItemOwner,
    /// Whose item the templates of the declaration holding the one being compiled read as `item`,
    /// which the `each` of a declaration reads.
    outer_item: ItemOwner,
}

/// Whose item a template reads as `item`, which decides whether what it reads of the item travels
/// with the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemOwner {
    /// The item the entity is produced for, when its entity template declares `each`, which each
    /// record keeps for the templates resolved once the entity's records are merged.
    Entity,
    /// The item a declaration with `each` renders its instance for, which the declaration's own
    /// `each` gives from the record, so no record keeps it.
    Declaration,
}

impl<'r> DeclarationCompiler<'r> {
    /// A compiler reading nothing yet, compiling the templates of `document`, declared in the entity
    /// template `entity` when the document names its entity templates, against `runner`.
    pub(crate) const fn new(
        runner: &'r mut TemplateRunner,
        document: Arc<Path>,
        entity: Option<Arc<EntityLabel>>,
        namespaces: TemplateNamespaces,
    ) -> DeclarationCompiler<'r> {
        DeclarationCompiler {
            runner,
            document,
            entity,
            namespaces,
            reads: SourceReads::nothing(),
            bindings: BindingReads::nothing(),
            item: ItemOwner::Entity,
            outer_item: ItemOwner::Entity,
        }
    }

    /// The source keys every template compiled read, and what those resolved once the entity's
    /// records are merged read of `ids` and `item`.
    pub(crate) fn into_reads(self) -> (SourceReads, BindingReads) {
        (self.reads, self.bindings)
    }

    /// What `compile` compiles, as templates rendered while a record is expanded, whose reads of
    /// `ids` and `item` never travel with the record: an entity's `id`, `scope`, `expiresAt` and
    /// `each`.
    pub(crate) fn rendered_on_expansion<T>(&mut self, compile: impl FnOnce(&mut DeclarationCompiler<'r>) -> Result<T>) -> Result<T> {
        let kept = mem::replace(&mut self.bindings, BindingReads::nothing());
        let compiled = compile(self);
        self.bindings = kept;
        compiled
    }

    /// What `compile` compiles, as the objects of a relationship that the records of one entity join
    /// rather than choose between: a `Relationship` of several objects and a `ListRelationship`.
    ///
    /// They are rendered while a record is expanded, from the whole record, so what they read never
    /// travels with it, and since every record's objects are kept, no field they read loses a value
    /// when records merge, so none counts toward a disagreement between them. A field another
    /// template reads still does.
    pub(crate) fn joined_on_expansion<T>(&mut self, compile: impl FnOnce(&mut DeclarationCompiler<'r>) -> Result<T>) -> Result<T> {
        let kept = mem::replace(&mut self.reads, SourceReads::nothing());
        let compiled = self.rendered_on_expansion(compile);
        self.reads = kept;
        compiled
    }

    /// What `compile` compiles, as the templates of a declaration with `each`, which read the item of
    /// that `each` as `item` rather than the item of the entity or of a declaration holding it.
    fn own_items<T>(&mut self, compile: impl FnOnce(&mut DeclarationCompiler<'r>) -> Result<T>) -> Result<T> {
        let kept = (self.item, self.outer_item);
        self.outer_item = self.item;
        self.item = ItemOwner::Declaration;
        let compiled = compile(self);
        (self.item, self.outer_item) = kept;
        compiled
    }

    /// What `compile` compiles, as the `each` of the declaration being compiled, which reads `item`
    /// as the templates of the declaration holding it do.
    pub(crate) fn outer_items<T>(&mut self, compile: impl FnOnce(&mut DeclarationCompiler<'r>) -> Result<T>) -> Result<T> {
        let kept = self.item;
        self.item = self.outer_item;
        let compiled = compile(self);
        self.item = kept;
        compiled
    }

    /// What a template reading `reads` of `ids` and `item` reads of them that travels with the
    /// record: nothing of an item a declaration's `each` gives.
    fn kept_bindings(&self, reads: BindingReads) -> BindingReads {
        match self.item {
            ItemOwner::Entity => reads,
            ItemOwner::Declaration => reads.without_item(),
        }
    }

    /// Where a template declared at `site` of the document is.
    pub(crate) fn location(&self, site: TemplateSite) -> TemplateLocation {
        TemplateLocation {
            root: DeclarationRoot::new(Arc::clone(&self.document), self.entity.as_ref().map(Arc::clone)),
            site,
        }
    }

    /// Compiles the author's template `source`, declared at `site`.
    ///
    /// # Errors
    /// Returns [`MappingError::UncompilableTemplate`] naming the site when it cannot be compiled.
    pub(crate) fn template(&mut self, source: &TemplateSource, site: TemplateSite) -> Result<CompiledTemplate> {
        let location = self.location(site);
        let compiled = self
            .runner
            .compile(source, &location, self.namespaces)
            .map_err(|source| MappingError::UncompilableTemplate {
                location: Box::new(location),
                source,
            })?;
        self.reads.absorb(self.runner.source_reads(&compiled));
        if self.namespaces.reads_entities() {
            let reads = self.kept_bindings(BindingReads::of_source(source.as_str()));
            self.bindings.absorb(reads);
        }
        Ok(compiled)
    }

    /// Compiles the URI template `template`, declared at `site`, under its own namespaces.
    ///
    /// # Errors
    /// Returns [`MappingError::UncompilableTemplate`] naming the site when one of its templates
    /// cannot be compiled.
    pub(crate) fn uri(&mut self, template: &UriTemplate, site: TemplateSite) -> Result<CompiledUriTemplate> {
        let location = self.location(site);
        let compiled = self
            .runner
            .compile_uri(template, &location)
            .map_err(|source| MappingError::UncompilableTemplate {
                location: Box::new(location),
                source,
            })?;
        self.reads.absorb(self.runner.uri_source_reads(&compiled));
        let reads = self.kept_bindings(template.binding_reads());
        self.bindings.absorb(reads);
        Ok(compiled)
    }

    /// Compiles the items an `each` list is read from, declared at `site`.
    ///
    /// # Errors
    /// Returns [`MappingError::UncompilableTemplate`] naming the site when a template cannot be
    /// compiled.
    pub(crate) fn item_source(&mut self, items: &ItemSource<Written>, site: &TemplateSite) -> Result<ItemSource<Compiled>> {
        match items {
            // The site names the template compiled here, so the compilation takes its own copy.
            ItemSource::Template(template) => Ok(ItemSource::Template(self.template(template, site.clone())?)),
            ItemSource::V4Tokens(templates) => Ok(ItemSource::V4Tokens(
                // The site names every template compiled here, so each compilation takes its own copy.
                templates.try_mapped_ref(|template| self.template(template, site.clone()))?,
            )),
        }
    }

    /// Compiles every attribute of an entity template, in declaration order.
    ///
    /// # Errors
    /// Returns [`MappingError::UncompilableTemplate`] naming the first declaration holding a
    /// template that cannot be compiled.
    pub(crate) fn attributes(
        &mut self,
        attributes: &IndexMap<NameBuf, AttributeInstances<Written>>,
    ) -> Result<IndexMap<NameBuf, AttributeInstances<Compiled>>> {
        attributes
            .iter()
            // The compiled model owns its names, held apart from the document it was compiled from.
            .map(|(name, instances)| Ok((name.clone(), self.instances(None, name, instances)?)))
            .collect()
    }

    /// Compiles the declaration `name`, or each of its instances, held beneath the declarations
    /// `owners` frames.
    fn instances(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        instances: &AttributeInstances<Written>,
    ) -> Result<AttributeInstances<Compiled>> {
        Ok(match instances {
            AttributeInstances::Single(declaration) => AttributeInstances::Single(Box::new(self.declaration(owners, name, declaration)?)),
            AttributeInstances::Multiple(instances) => {
                AttributeInstances::Multiple(instances.try_mapped_ref(|declaration| self.declaration(owners, name, declaration))?)
            }
        })
    }

    /// Compiles the declaration `name`, held beneath the declarations `owners` frames, and
    /// everything nested beneath it; every template of a declaration with `each` but the `each`
    /// itself reads the item of that `each`.
    fn declaration(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        declaration: &AttributeDeclaration<Written>,
    ) -> Result<AttributeDeclaration<Compiled>> {
        match declaration.each() {
            None => self.typed_declaration(owners, name, declaration),
            Some(_) => self.own_items(|compiler| compiler.typed_declaration(owners, name, declaration)),
        }
    }

    /// Compiles the declaration `name` of its type, held beneath the declarations `owners` frames,
    /// and everything nested beneath it.
    fn typed_declaration(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        declaration: &AttributeDeclaration<Written>,
    ) -> Result<AttributeDeclaration<Compiled>> {
        let site = || TemplateSite::Attribute(DeclarationTrail::path_of(owners, name));
        Ok(match declaration {
            AttributeDeclaration::Property(declared) => AttributeDeclaration::Property(
                PropertyDeclaration::builder()
                    .value(self.property_value(owners, name, declared.value())?)
                    .qualifiers(self.qualifiers(owners, name, declared.qualifiers())?)
                    .unit_code(self.qualifier(owners, name, AttributeQualifier::UnitCode, declared.unit_code().as_ref())?)
                    // The compiled model owns its names and datatypes, held apart from the document it is compiled from.
                    .value_type(declared.value_type().clone())
                    .sub_attributes(self.sub_attributes(owners, name, declared.sub_attributes())?)
                    .build(),
            ),
            AttributeDeclaration::GeoProperty(declared) => AttributeDeclaration::GeoProperty(
                GeoPropertyDeclaration::builder()
                    .value(self.geo_property_value(owners, name, declared.value())?)
                    .qualifiers(self.qualifiers(owners, name, declared.qualifiers())?)
                    // The compiled model owns its names and datatypes, held apart from the document it is compiled from.
                    .value_type(declared.value_type().clone())
                    .sub_attributes(self.sub_attributes(owners, name, declared.sub_attributes())?)
                    .build(),
            ),
            AttributeDeclaration::LanguageProperty(declared) => AttributeDeclaration::LanguageProperty(
                LanguagePropertyDeclaration::builder()
                    .value(self.language_value(owners, name, declared.value())?)
                    .reading(*declared.reading())
                    .qualifiers(self.qualifiers(owners, name, declared.qualifiers())?)
                    // The compiled model owns its names and datatypes, held apart from the document it is compiled from.
                    .value_type(declared.value_type().clone())
                    .sub_attributes(self.sub_attributes(owners, name, declared.sub_attributes())?)
                    .build(),
            ),
            AttributeDeclaration::VocabProperty(declared) => AttributeDeclaration::VocabProperty(
                VocabPropertyDeclaration::builder()
                    .value(self.vocab_property_value(owners, name, declared.value())?)
                    .qualifiers(self.qualifiers(owners, name, declared.qualifiers())?)
                    // The compiled model owns its names and datatypes, held apart from the document it is compiled from.
                    .value_type(declared.value_type().clone())
                    .sub_attributes(self.sub_attributes(owners, name, declared.sub_attributes())?)
                    .build(),
            ),
            AttributeDeclaration::ListProperty(declared) => AttributeDeclaration::ListProperty(
                ListPropertyDeclaration::builder()
                    .value(self.list_property_value(owners, name, declared.value())?)
                    .qualifiers(self.qualifiers(owners, name, declared.qualifiers())?)
                    // The compiled model owns its names and datatypes, held apart from the document it is compiled from.
                    .value_type(declared.value_type().clone())
                    .sub_attributes(self.sub_attributes(owners, name, declared.sub_attributes())?)
                    .build(),
            ),
            AttributeDeclaration::JsonProperty(declared) => AttributeDeclaration::JsonProperty(
                JsonPropertyDeclaration::builder()
                    .value(self.json_property_value(owners, name, declared.value())?)
                    .qualifiers(self.qualifiers(owners, name, declared.qualifiers())?)
                    // The compiled model owns its names and datatypes, held apart from the document it is compiled from.
                    .value_type(declared.value_type().clone())
                    .sub_attributes(self.sub_attributes(owners, name, declared.sub_attributes())?)
                    .build(),
            ),
            AttributeDeclaration::Relationship(declared) => AttributeDeclaration::Relationship(
                RelationshipDeclaration::builder()
                    .object(match declared.object() {
                        // Records that give one entity keep the object of the first that names one,
                        // so what the object reads, of the record and through `ids` and `item`, counts
                        // toward a disagreement between them, and what it reads of `ids` and `item`
                        // travels with each record for that.
                        RelationshipObjects::One(template) => RelationshipObjects::One(self.uri(template, site())?),
                        RelationshipObjects::List(templates) => {
                            RelationshipObjects::List(self.joined_on_expansion(|compiler| templates.try_mapped_ref(|template| compiler.uri(template, site())))?)
                        }
                    })
                    // The compiled model owns its names and datatypes, held apart from the document it is compiled from.
                    .object_type(declared.object_type().clone())
                    .qualifiers(self.qualifiers(owners, name, declared.qualifiers())?)
                    .sub_attributes(self.sub_attributes(owners, name, declared.sub_attributes())?)
                    .build(),
            ),
            AttributeDeclaration::ListRelationship(declared) => AttributeDeclaration::ListRelationship(
                ListRelationshipDeclaration::builder()
                    .object_list(self.joined_on_expansion(|compiler| {
                        Ok(match declared.object_list() {
                            ObjectListDeclaration::Template(template) => ObjectListDeclaration::Template(compiler.uri(template, site())?),
                            ObjectListDeclaration::Elements(templates) => {
                                ObjectListDeclaration::Elements(templates.try_mapped_ref(|template| compiler.uri(template, site()))?)
                            }
                            ObjectListDeclaration::Each { items, object } => ObjectListDeclaration::Each {
                                items: compiler.item_source(items, &site())?,
                                object: compiler.uri(object, site())?,
                            },
                        })
                    })?)
                    // The compiled model owns its names and datatypes, held apart from the document it is compiled from.
                    .object_type(declared.object_type().clone())
                    .qualifiers(self.qualifiers(owners, name, declared.qualifiers())?)
                    .sub_attributes(self.sub_attributes(owners, name, declared.sub_attributes())?)
                    .build(),
            ),
        })
    }

    /// Compiles the sub-attributes of the declaration `name`, each a declaration beneath it.
    fn sub_attributes(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        sub_attributes: &SubAttributes<Written>,
    ) -> Result<SubAttributes<Compiled>> {
        let frame = DeclarationTrail::below(name, Nesting::SubAttribute, owners);
        sub_attributes
            .iter()
            // The compiled model owns its names, held apart from the document it was compiled from.
            .map(|(sub, instances)| Ok((sub.clone(), self.instances(Some(&frame), sub, instances)?)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        compilation_fixture::{
            BROKEN,
            NAMESPACES,
            broken_uri,
            compiled,
            compiled_uri,
            document,
            keys,
            label,
            name,
            single,
            source,
            text,
            uri_template,
            written,
        },
        compiled::declaration_compilation::DeclarationCompiler,
        conversion::{
            json_conversion::JsonConversion,
            list_conversion::ListConversion,
            property_conversion::PropertyConversion,
            value_reading::{IdentifierReading, ValueReading},
        },
        document::{
            attribute_declaration::{AttributeDeclaration, SubAttributes},
            attribute_instances::AttributeInstances,
            coordinate_reading::CoordinateReading,
            dataset_id_declaration::DatasetIdDeclaration,
            geo_property_declaration::{GeoPropertyDeclaration, GeoPropertyValue},
            item_source::ItemSource,
            json_property_declaration::{JsonPropertyDeclaration, JsonPropertyValue},
            language_map_reading::LanguageMapReading,
            language_property_declaration::{LanguagePropertyDeclaration, LanguageValue},
            list_property_declaration::{ListPropertyDeclaration, ListPropertyValue},
            list_relationship_declaration::ListRelationshipDeclaration,
            member_declaration::MemberDeclaration,
            object_list_declaration::ObjectListDeclaration,
            property_declaration::{PropertyDeclaration, PropertyValue},
            qualifiers::{QualifierDeclaration, Qualifiers},
            relationship_declaration::RelationshipDeclaration,
            relationship_objects::RelationshipObjects,
            structured_value::StructuredValue,
            template_form::{Compiled, Written},
            value_declaration::ValueDeclaration,
            value_part::ValuePart,
            vocab_property_declaration::{VocabPropertyDeclaration, VocabPropertyValue},
        },
        error::{MappingError, Result},
        source_reads::SourceReads,
        template::{CompiledTemplate, runner::TemplateRunner},
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_geometry::{geometry::GeometryKind, policy::GeometryPolicy, strategy::Altitude, target::GeometryTarget};
    use cassiopeia_ngsi_ld::{
        entity::{attribute::language_key::LanguageKey, attribute_path::AttributePath, name::NameBuf, value_type::ValueType},
        value::types::TemporalValueType,
    };
    use indexmap::IndexMap;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use vec1::vec1;

    /// The site of the declaration reached from the top-level attribute `root` through
    /// `sub_attributes`, then into the structured value through `members`.
    fn site(root: &str, sub_attributes: &[&str], members: &[&str]) -> TemplateSite {
        TemplateSite::Attribute(AttributePath::new(
            name(root),
            sub_attributes.iter().map(|sub| name(sub)).collect(),
            members.iter().map(|member| name(member)).collect(),
        ))
    }

    /// The site of the top-level attribute `temperature` itself.
    fn temperature() -> TemplateSite {
        site("temperature", &[], &[])
    }

    fn policy() -> GeometryPolicy {
        GeometryPolicy::builder().altitude(Altitude::Drop).build()
    }

    fn compiled_value(template: &str, site: TemplateSite) -> ValueDeclaration<Compiled> {
        ValueDeclaration::Structured(StructuredValue::Template(compiled(template, site)))
    }

    fn qualifier(template: &str) -> QualifierDeclaration<Written> {
        QualifierDeclaration::new(written(template), text())
    }

    fn compiled_qualifier(template: &str, site: TemplateSite) -> QualifierDeclaration<Compiled> {
        QualifierDeclaration::new(compiled_value(template, site), text())
    }

    fn property_value(value: ValueDeclaration<Written>) -> PropertyValue<Written> {
        PropertyValue::new(value, text(), GeometryPolicy::default())
    }

    /// A `Property` reading `value` as text, carrying `sub_attributes`.
    fn property_holding(value: ValueDeclaration<Written>, sub_attributes: SubAttributes<Written>) -> AttributeDeclaration<Written> {
        AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(property_value(value))
                .sub_attributes(sub_attributes)
                .build(),
        )
    }

    fn property(template: &str) -> AttributeDeclaration<Written> {
        property_holding(written(template), SubAttributes::default())
    }

    /// A compiled `Property` reading `template` as text, declared at `site`, with nothing else.
    fn property_holding_compiled(template: &str, site: TemplateSite) -> AttributeDeclaration<Compiled> {
        AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(PropertyValue::new(compiled_value(template, site), text(), GeometryPolicy::default()))
                .build(),
        )
    }

    fn attributes(declarations: Vec<(&str, AttributeInstances<Written>)>) -> IndexMap<NameBuf, AttributeInstances<Written>> {
        declarations.into_iter().map(|(attribute, instances)| (name(attribute), instances)).collect()
    }

    /// What compiling `attributes` gives, and the source keys the templates compiled read.
    fn compile_all(attributes: &IndexMap<NameBuf, AttributeInstances<Written>>) -> (Result<IndexMap<NameBuf, AttributeInstances<Compiled>>>, SourceReads) {
        let mut runner = TemplateRunner::new();
        let mut compiler = DeclarationCompiler::new(&mut runner, document(), None, NAMESPACES);
        let result = compiler.attributes(attributes);
        (result, compiler.into_reads().0)
    }

    /// What compiling `declaration`, the top-level attribute `temperature`, gives.
    fn compile(declaration: AttributeDeclaration<Written>) -> AttributeDeclaration<Compiled> {
        let (compiled, _) = compile_all(&attributes(vec![("temperature", single(declaration))]));
        compiled.unwrap().get("temperature").unwrap().first().clone()
    }

    /// The source keys read by compiling `declaration`, the top-level attribute `temperature`.
    fn reads_of(declaration: AttributeDeclaration<Written>) -> SourceReads {
        compile_all(&attributes(vec![("temperature", single(declaration))])).1
    }

    /// The error compiling `declaration`, the top-level attribute `temperature`, is refused with.
    fn refusal(declaration: AttributeDeclaration<Written>) -> MappingError {
        compile_all(&attributes(vec![("temperature", single(declaration))])).0.err().unwrap()
    }

    /// Asserts that `error` refuses the broken template, declared at `site` of the document.
    fn assert_refused_at(error: MappingError, site: TemplateSite) {
        let MappingError::UncompilableTemplate { location, source: cause } = error else {
            panic!("expected an uncompilable template");
        };

        assert_eq!(*location, TemplateLocation::new(document(), site));
        assert_eq!(cause.template(), &source(BROKEN));
    }

    #[test]
    fn a_property_keeps_its_reading_geometry_policy_and_value_type_and_compiles_its_qualifiers() {
        let datatype = ValueType::new("xsd:decimal").unwrap();
        let declared = AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(PropertyValue::new(written("{{ t }}"), PropertyConversion::One(ValueReading::Float), policy()))
                .value_type(Some(datatype.clone()))
                .unit_code(Some(qualifier("CEL")))
                .qualifiers(Qualifiers::new(
                    Some(DatasetIdDeclaration::V4(qualifier("{{ id }}"))),
                    Some(QualifierDeclaration::new(
                        written("{{ at }}"),
                        PropertyConversion::One(ValueReading::Temporal(TemporalValueType::DateTime)),
                    )),
                    Some(qualifier("{{ until }}")),
                ))
                .build(),
        );

        let expected = AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(PropertyValue::new(
                    compiled_value("{{ t }}", temperature()),
                    PropertyConversion::One(ValueReading::Float),
                    policy(),
                ))
                .value_type(Some(datatype))
                .unit_code(Some(compiled_qualifier("CEL", site("temperature", &["unitCode"], &[]))))
                .qualifiers(Qualifiers::new(
                    Some(DatasetIdDeclaration::V4(compiled_qualifier(
                        "{{ id }}",
                        site("temperature", &["datasetId"], &[]),
                    ))),
                    Some(QualifierDeclaration::new(
                        compiled_value("{{ at }}", site("temperature", &["observedAt"], &[])),
                        PropertyConversion::One(ValueReading::Temporal(TemporalValueType::DateTime)),
                    )),
                    Some(compiled_qualifier("{{ until }}", site("temperature", &["expiresAt"], &[]))),
                ))
                .build(),
        );
        assert_eq!(compile(declared), expected);
    }

    #[test]
    fn a_property_declaring_no_qualifier_no_unit_code_and_no_value_type_compiles_to_none_of_them() {
        let compiled = compile(property("{{ t }}"));

        assert_eq!(compiled.qualifiers(), &Qualifiers::default());
        assert_eq!(compiled.unit_code(), None);
        assert_eq!(compiled.value_type(), None);
        assert!(compiled.sub_attributes().is_empty());
    }

    #[test]
    fn a_geo_property_keeps_its_target_geometry_policy_and_value_type() {
        let datatype = ValueType::new("GeoJSON").unwrap();
        let target = GeometryTarget::Coerce(GeometryKind::Point);
        let declared = AttributeDeclaration::GeoProperty(
            GeoPropertyDeclaration::builder()
                .value(GeoPropertyValue::new(written("{{ geom }}"), target, policy(), CoordinateReading::V4))
                .value_type(Some(datatype.clone()))
                .qualifiers(Qualifiers::new(Some(DatasetIdDeclaration::V4(qualifier("{{ id }}"))), None, None))
                .build(),
        );

        let expected = AttributeDeclaration::GeoProperty(
            GeoPropertyDeclaration::builder()
                .value(GeoPropertyValue::new(
                    compiled_value("{{ geom }}", temperature()),
                    target,
                    policy(),
                    CoordinateReading::V4,
                ))
                .value_type(Some(datatype))
                .qualifiers(Qualifiers::new(
                    Some(DatasetIdDeclaration::V4(compiled_qualifier(
                        "{{ id }}",
                        site("temperature", &["datasetId"], &[]),
                    ))),
                    None,
                    None,
                ))
                .build(),
        );
        assert_eq!(compile(declared), expected);
    }

    #[test]
    fn a_language_property_compiles_every_entry_of_its_map_in_order_under_the_attribute() {
        let (english, slovene) = (LanguageKey::new("en").unwrap(), LanguageKey::new("sl").unwrap());
        let declared = AttributeDeclaration::LanguageProperty(
            LanguagePropertyDeclaration::builder()
                .reading(LanguageMapReading::V4)
                .value(LanguageValue::Map(IndexMap::from_iter([
                    (slovene.clone(), written("{{ sl }}")),
                    (english.clone(), written("{{ en }}")),
                ])))
                .value_type(Some(ValueType::lang_string()))
                .build(),
        );

        let compiled = compile(declared);

        let expected = AttributeDeclaration::LanguageProperty(
            LanguagePropertyDeclaration::builder()
                .reading(LanguageMapReading::V4)
                .value(LanguageValue::Map(IndexMap::from_iter([
                    (slovene.clone(), compiled_value("{{ sl }}", temperature())),
                    (english.clone(), compiled_value("{{ en }}", temperature())),
                ])))
                .value_type(Some(ValueType::lang_string()))
                .build(),
        );
        assert_eq!(compiled, expected);
        let AttributeDeclaration::LanguageProperty(language) = compiled else {
            panic!("expected a language property");
        };
        let LanguageValue::Map(entries) = language.value() else {
            panic!("expected a language map");
        };
        assert_eq!(entries.keys().collect::<Vec<_>>(), vec![&slovene, &english]);
    }

    #[test]
    fn a_language_property_read_whole_compiles_the_one_value_that_is_its_map() {
        let declared = AttributeDeclaration::LanguageProperty(
            LanguagePropertyDeclaration::builder()
                .reading(LanguageMapReading::V4)
                .value(LanguageValue::Whole(written("{{ labels }}")))
                .build(),
        );

        let expected = AttributeDeclaration::LanguageProperty(
            LanguagePropertyDeclaration::builder()
                .reading(LanguageMapReading::V4)
                .value(LanguageValue::Whole(compiled_value("{{ labels }}", temperature())))
                .build(),
        );
        assert_eq!(compile(declared), expected);
    }

    #[test]
    fn a_vocab_property_keeps_the_identifier_it_is_read_as() {
        let declared = AttributeDeclaration::VocabProperty(
            VocabPropertyDeclaration::builder()
                .value(VocabPropertyValue::V4 {
                    value: written("{{ kind }}"),
                    reading: IdentifierReading::Urn,
                })
                .value_type(Some(ValueType::new("xsd:anyURI").unwrap()))
                .build(),
        );

        let expected = AttributeDeclaration::VocabProperty(
            VocabPropertyDeclaration::builder()
                .value(VocabPropertyValue::V4 {
                    value: compiled_value("{{ kind }}", temperature()),
                    reading: IdentifierReading::Urn,
                })
                .value_type(Some(ValueType::new("xsd:anyURI").unwrap()))
                .build(),
        );
        assert_eq!(compile(declared), expected);
    }

    #[test]
    fn a_list_property_keeps_how_its_items_are_read_its_geometry_policy_and_value_type() {
        let reading = ListConversion::Each(ValueReading::Integer);
        let declared = AttributeDeclaration::ListProperty(
            ListPropertyDeclaration::builder()
                .value(ListPropertyValue::new(written("{{ counts }}"), reading, policy()))
                .value_type(Some(ValueType::new("xsd:integer").unwrap()))
                .build(),
        );

        let expected = AttributeDeclaration::ListProperty(
            ListPropertyDeclaration::builder()
                .value(ListPropertyValue::new(compiled_value("{{ counts }}", temperature()), reading, policy()))
                .value_type(Some(ValueType::new("xsd:integer").unwrap()))
                .build(),
        );
        assert_eq!(compile(declared), expected);
    }

    #[test]
    fn a_json_property_keeps_the_conversion_its_json_is_read_with() {
        let declared = AttributeDeclaration::JsonProperty(
            JsonPropertyDeclaration::builder()
                .value(JsonPropertyValue::new(written("{{ payload }}"), JsonConversion::Object))
                .build(),
        );

        let expected = AttributeDeclaration::JsonProperty(
            JsonPropertyDeclaration::builder()
                .value(JsonPropertyValue::new(compiled_value("{{ payload }}", temperature()), JsonConversion::Object))
                .build(),
        );
        assert_eq!(compile(declared), expected);
    }

    #[test]
    fn a_relationship_keeps_its_object_type_and_compiles_its_object_and_qualifiers() {
        let declared = AttributeDeclaration::Relationship(
            RelationshipDeclaration::builder()
                .object(RelationshipObjects::One(uri_template("urn:ngsi-ld:Owner:{{ owner }}")))
                .object_type(Some(name("Owner").into()))
                .qualifiers(Qualifiers::new(Some(DatasetIdDeclaration::V4(qualifier("{{ id }}"))), None, None))
                .build(),
        );

        let expected = AttributeDeclaration::Relationship(
            RelationshipDeclaration::builder()
                .object(RelationshipObjects::One(compiled_uri("urn:ngsi-ld:Owner:{{ owner }}", temperature())))
                .object_type(Some(name("Owner").into()))
                .qualifiers(Qualifiers::new(
                    Some(DatasetIdDeclaration::V4(compiled_qualifier(
                        "{{ id }}",
                        site("temperature", &["datasetId"], &[]),
                    ))),
                    None,
                    None,
                ))
                .build(),
        );
        assert_eq!(compile(declared), expected);
    }

    #[test]
    fn a_list_relationship_in_a_list_position_compiles_its_one_object_template() {
        let declared = AttributeDeclaration::ListRelationship(
            ListRelationshipDeclaration::builder()
                .object_list(ObjectListDeclaration::Template(uri_template("{{ owners }}")))
                .object_type(Some(name("Owner").into()))
                .build(),
        );

        let expected = AttributeDeclaration::ListRelationship(
            ListRelationshipDeclaration::builder()
                .object_list(ObjectListDeclaration::Template(compiled_uri("{{ owners }}", temperature())))
                .object_type(Some(name("Owner").into()))
                .build(),
        );
        assert_eq!(compile(declared), expected);
    }

    #[test]
    fn a_list_relationship_with_an_each_list_compiles_its_items_and_its_object_under_the_attribute() {
        let declared = AttributeDeclaration::ListRelationship(
            ListRelationshipDeclaration::builder()
                .object_list(ObjectListDeclaration::Each {
                    items: ItemSource::V4Tokens(vec1![source("{{ owners }}"), source("{{ others }}")]),
                    object: uri_template("urn:ngsi-ld:Owner:{{ item }}"),
                })
                .build(),
        );

        let expected = AttributeDeclaration::ListRelationship(
            ListRelationshipDeclaration::builder()
                .object_list(ObjectListDeclaration::Each {
                    items: ItemSource::V4Tokens(vec1![compiled("{{ owners }}", temperature()), compiled("{{ others }}", temperature())]),
                    object: compiled_uri("urn:ngsi-ld:Owner:{{ item }}", temperature()),
                })
                .build(),
        );
        assert_eq!(compile(declared), expected);
    }

    #[test]
    fn sub_attributes_are_compiled_in_order_each_under_its_path_from_the_top_level_attribute() {
        let level = property_holding(written("{{ lvl }}"), SubAttributes::default());
        let accuracy = AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(property_value(written("{{ acc }}")))
                .qualifiers(Qualifiers::new(None, Some(qualifier("{{ acc_at }}")), None))
                .sub_attributes(SubAttributes::from_iter([(name("level"), AttributeInstances::Single(Box::new(level)))]))
                .build(),
        );
        let source_link = AttributeDeclaration::Relationship(
            RelationshipDeclaration::builder()
                .object(RelationshipObjects::One(uri_template("urn:ngsi-ld:S:{{ s }}")))
                .build(),
        );
        let declared = property_holding(
            written("{{ t }}"),
            SubAttributes::from_iter([
                (name("source"), AttributeInstances::Single(Box::new(source_link))),
                (name("accuracy"), AttributeInstances::Single(Box::new(accuracy))),
            ]),
        );

        let compiled = compile(declared);

        let expected_level = property_holding_compiled("{{ lvl }}", site("temperature", &["accuracy", "level"], &[]));
        let expected_accuracy = AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(PropertyValue::new(
                    compiled_value("{{ acc }}", site("temperature", &["accuracy"], &[])),
                    text(),
                    GeometryPolicy::default(),
                ))
                .qualifiers(Qualifiers::new(
                    None,
                    Some(compiled_qualifier("{{ acc_at }}", site("temperature", &["accuracy", "observedAt"], &[]))),
                    None,
                ))
                .sub_attributes(SubAttributes::from_iter([(
                    name("level"),
                    AttributeInstances::Single(Box::new(expected_level)),
                )]))
                .build(),
        );
        let expected_source = AttributeDeclaration::Relationship(
            RelationshipDeclaration::builder()
                .object(RelationshipObjects::One(compiled_uri(
                    "urn:ngsi-ld:S:{{ s }}",
                    site("temperature", &["source"], &[]),
                )))
                .build(),
        );
        assert_eq!(
            compiled.sub_attributes().keys().map(NameBuf::to_string).collect::<Vec<_>>(),
            vec!["source".to_owned(), "accuracy".to_owned()]
        );
        assert_eq!(compiled.sub_attributes().get("source").map(AttributeInstances::first), Some(&expected_source));
        assert_eq!(
            compiled.sub_attributes().get("accuracy").map(AttributeInstances::first),
            Some(&expected_accuracy)
        );
    }

    #[test]
    fn a_literal_value_is_kept_as_declared_and_reads_nothing() {
        let compiled = compile(property_holding(
            ValueDeclaration::Structured(StructuredValue::Literal(json!(21.5))),
            SubAttributes::default(),
        ));

        assert_eq!(
            compiled,
            AttributeDeclaration::Property(
                PropertyDeclaration::builder()
                    .value(PropertyValue::new(
                        ValueDeclaration::Structured(StructuredValue::Literal(json!(21.5))),
                        text(),
                        GeometryPolicy::default()
                    ))
                    .build()
            )
        );
        assert_eq!(
            reads_of(property_holding(
                ValueDeclaration::Structured(StructuredValue::Literal(json!(21.5))),
                SubAttributes::default()
            )),
            SourceReads::nothing()
        );
    }

    #[test]
    fn the_parts_of_a_list_form_value_compile_as_templates_or_as_the_json_text_of_a_literal() {
        let declared = property_holding(
            ValueDeclaration::Parts(vec![
                ValuePart::Template(source("{{ a }}")),
                ValuePart::Literal(json!(7)),
                ValuePart::Literal(json!(true)),
                ValuePart::Literal(json!("text")),
                ValuePart::Template(source("-")),
            ]),
            SubAttributes::default(),
        );

        let expected = AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(PropertyValue::new(
                    ValueDeclaration::Parts(vec![
                        compiled("{{ a }}", temperature()),
                        CompiledTemplate::Static("7".to_owned()),
                        CompiledTemplate::Static("true".to_owned()),
                        CompiledTemplate::Static("\"text\"".to_owned()),
                        CompiledTemplate::Static("-".to_owned()),
                    ]),
                    text(),
                    GeometryPolicy::default(),
                ))
                .build(),
        );
        assert_eq!(compile(declared.clone()), expected);
        assert_eq!(reads_of(declared), keys(&["a"]));
    }

    #[test]
    fn an_empty_list_of_parts_stays_empty() {
        let compiled = compile(property_holding(ValueDeclaration::Parts(Vec::new()), SubAttributes::default()));

        assert_eq!(
            compiled,
            AttributeDeclaration::Property(
                PropertyDeclaration::builder()
                    .value(PropertyValue::new(ValueDeclaration::Parts(Vec::new()), text(), GeometryPolicy::default()))
                    .build()
            )
        );
    }

    #[test]
    fn the_members_of_a_structured_value_are_compiled_in_order_each_under_its_path_into_the_value() {
        let geo = MemberDeclaration::Property(property_value(ValueDeclaration::Members(IndexMap::from_iter([(
            name("lat"),
            MemberDeclaration::Property(property_value(written("{{ lat }}"))),
        )]))));
        let declared = property_holding(
            ValueDeclaration::Members(IndexMap::from_iter([
                (name("street"), MemberDeclaration::Property(property_value(written("{{ street }}")))),
                (
                    name("area"),
                    MemberDeclaration::GeoProperty(GeoPropertyValue::new(
                        written("{{ area }}"),
                        GeometryTarget::Preserve,
                        policy(),
                        CoordinateReading::V4,
                    )),
                ),
                (name("geo"), geo),
            ])),
            SubAttributes::default(),
        );

        let compiled = compile(declared.clone());

        let expected_geo = MemberDeclaration::Property(PropertyValue::new(
            ValueDeclaration::Members(IndexMap::from_iter([(
                name("lat"),
                MemberDeclaration::Property(PropertyValue::new(
                    compiled_value("{{ lat }}", site("temperature", &[], &["geo", "lat"])),
                    text(),
                    GeometryPolicy::default(),
                )),
            )])),
            text(),
            GeometryPolicy::default(),
        ));
        let expected = AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(PropertyValue::new(
                    ValueDeclaration::Members(IndexMap::from_iter([
                        (
                            name("street"),
                            MemberDeclaration::Property(PropertyValue::new(
                                compiled_value("{{ street }}", site("temperature", &[], &["street"])),
                                text(),
                                GeometryPolicy::default(),
                            )),
                        ),
                        (
                            name("area"),
                            MemberDeclaration::GeoProperty(GeoPropertyValue::new(
                                compiled_value("{{ area }}", site("temperature", &[], &["area"])),
                                GeometryTarget::Preserve,
                                policy(),
                                CoordinateReading::V4,
                            )),
                        ),
                        (name("geo"), expected_geo),
                    ])),
                    text(),
                    GeometryPolicy::default(),
                ))
                .build(),
        );
        assert_eq!(compiled, expected);
        assert_eq!(reads_of(declared), keys(&["area", "lat", "street"]));
    }

    #[test]
    fn the_instances_of_a_multi_attribute_are_compiled_in_order_under_the_attribute() {
        let instances = AttributeInstances::Multiple(vec1![property("{{ first }}"), property("{{ second }}")]);
        let declared = attributes(vec![("temperature", instances), ("humidity", single(property("{{ h }}")))]);

        let (compiled, reads) = compile_all(&declared);
        let compiled = compiled.unwrap();

        assert_eq!(
            compiled.keys().map(NameBuf::to_string).collect::<Vec<_>>(),
            vec!["temperature".to_owned(), "humidity".to_owned()]
        );
        assert_eq!(
            compiled.get("temperature"),
            Some(&AttributeInstances::Multiple(vec1![
                property_holding_compiled("{{ first }}", temperature()),
                property_holding_compiled("{{ second }}", temperature())
            ]))
        );
        assert_eq!(
            compiled.get("humidity"),
            Some(&AttributeInstances::Single(Box::new(property_holding_compiled(
                "{{ h }}",
                site("humidity", &[], &[])
            ))))
        );
        assert_eq!(reads, keys(&["first", "h", "second"]));
    }

    #[test]
    fn the_source_keys_read_are_the_union_of_what_every_template_but_a_joined_object_reads() {
        let declared = attributes(vec![
            (
                "temperature",
                single(AttributeDeclaration::Property(
                    PropertyDeclaration::builder()
                        .value(property_value(written("{{ a }}")))
                        .unit_code(Some(qualifier("{{ b }}")))
                        .qualifiers(Qualifiers::new(
                            Some(DatasetIdDeclaration::V4(qualifier("{{ c }}"))),
                            Some(qualifier("{{ d }}")),
                            Some(qualifier("{{ e }}")),
                        ))
                        .sub_attributes(SubAttributes::from_iter([(
                            name("accuracy"),
                            AttributeInstances::Single(Box::new(property("{{ f }}"))),
                        )]))
                        .build(),
                )),
            ),
            (
                "owner",
                single(AttributeDeclaration::Relationship(
                    RelationshipDeclaration::builder()
                        .object(RelationshipObjects::One(uri_template("urn:ngsi-ld:O:{{ g }}")))
                        .build(),
                )),
            ),
            (
                "owners",
                single(AttributeDeclaration::ListRelationship(
                    ListRelationshipDeclaration::builder()
                        .object_list(ObjectListDeclaration::Each {
                            items: ItemSource::V4Tokens(vec1![source("{{ h }}")]),
                            object: uri_template("urn:ngsi-ld:O:{{ item }}"),
                        })
                        .build(),
                )),
            ),
            (
                "label",
                single(property_holding(
                    ValueDeclaration::Parts(vec![ValuePart::Template(source("{{ i }}"))]),
                    SubAttributes::default(),
                )),
            ),
        ]);

        let (compiled, reads) = compile_all(&declared);

        assert!(compiled.is_ok());
        assert_eq!(reads, keys(&["a", "b", "c", "d", "e", "f", "g", "i"]));
    }

    /// A `Relationship` of the one object `object`.
    fn relationship_to(object: &str) -> AttributeDeclaration<Written> {
        AttributeDeclaration::Relationship(
            RelationshipDeclaration::builder()
                .object(RelationshipObjects::One(uri_template(object)))
                .build(),
        )
    }

    /// A `ListRelationship` whose objects are the list `objects` resolves to.
    fn list_relationship_to(objects: &str) -> AttributeDeclaration<Written> {
        AttributeDeclaration::ListRelationship(
            ListRelationshipDeclaration::builder()
                .object_list(ObjectListDeclaration::Template(uri_template(objects)))
                .build(),
        )
    }

    #[test]
    fn a_field_only_an_object_the_records_join_reads_counts_toward_no_disagreement() {
        let several = AttributeDeclaration::Relationship(
            RelationshipDeclaration::builder()
                .object(RelationshipObjects::List(vec1![
                    uri_template("urn:ngsi-ld:L:{{ a }}"),
                    uri_template("urn:ngsi-ld:L:{{ b }}")
                ]))
                .build(),
        );
        let declared = attributes(vec![
            ("owner", single(relationship_to("urn:ngsi-ld:O:{{ g }}"))),
            ("servedBy", single(several)),
            ("lines", single(list_relationship_to("{{ lines }}"))),
            ("label", single(property("{{ lines }}"))),
        ]);

        assert_eq!(compile_all(&declared).1, keys(&["g", "lines"]));
    }

    #[test]
    fn what_a_relationship_of_one_object_reads_of_ids_travels_with_the_record_and_a_joined_one_s_does_not() {
        let declared = attributes(vec![
            ("operator", single(relationship_to("{{ ids.operator }}"))),
            ("members", single(list_relationship_to("{{ ids.members }}"))),
        ]);
        let mut runner = TemplateRunner::new();
        let mut compiler = DeclarationCompiler::new(&mut runner, document(), None, NAMESPACES);

        compiler.attributes(&declared).unwrap();

        let (_, bindings) = compiler.into_reads();
        assert!(bindings.ids().reads(&label("operator")));
        assert!(!bindings.ids().reads(&label("members")));
    }

    #[test]
    fn a_declaration_whose_templates_are_all_literal_reads_no_source_key() {
        let declared = AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(property_value(written("static")))
                .unit_code(Some(qualifier("CEL")))
                .build(),
        );

        assert_eq!(reads_of(declared), SourceReads::nothing());
    }

    #[test]
    fn a_property_value_that_cannot_be_compiled_is_refused_naming_the_attribute_and_the_document() {
        let error = refusal(property(BROKEN));

        assert_eq!(
            error.to_string(),
            "The attribute `temperature` template in the mapping document at 'sensor.json5' cannot be compiled"
        );
        assert_refused_at(error, temperature());
    }

    #[test]
    fn a_qualifier_that_cannot_be_compiled_is_refused_naming_the_sub_attribute_it_is_declared_as() {
        for (qualifiers, qualifier_name) in [
            (Qualifiers::new(Some(DatasetIdDeclaration::V4(qualifier(BROKEN))), None, None), "datasetId"),
            (Qualifiers::new(None, Some(qualifier(BROKEN)), None), "observedAt"),
            (Qualifiers::new(None, None, Some(qualifier(BROKEN))), "expiresAt"),
        ] {
            let declared = AttributeDeclaration::Property(
                PropertyDeclaration::builder()
                    .value(property_value(written("{{ t }}")))
                    .qualifiers(qualifiers)
                    .build(),
            );

            assert_refused_at(refusal(declared), site("temperature", &[qualifier_name], &[]));
        }
    }

    #[test]
    fn a_unit_code_that_cannot_be_compiled_is_refused_naming_the_unit_code_sub_attribute() {
        let declared = AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(property_value(written("{{ t }}")))
                .unit_code(Some(qualifier(BROKEN)))
                .build(),
        );

        assert_refused_at(refusal(declared), site("temperature", &["unitCode"], &[]));
    }

    #[test]
    fn a_nested_template_that_cannot_be_compiled_is_refused_naming_its_whole_path() {
        let level = property(BROKEN);
        let accuracy = property_holding(
            written("{{ acc }}"),
            SubAttributes::from_iter([(name("level"), AttributeInstances::Single(Box::new(level)))]),
        );
        let declared = property_holding(
            written("{{ t }}"),
            SubAttributes::from_iter([(name("accuracy"), AttributeInstances::Single(Box::new(accuracy)))]),
        );

        assert_refused_at(refusal(declared), site("temperature", &["accuracy", "level"], &[]));
    }

    #[test]
    fn a_member_that_cannot_be_compiled_is_refused_naming_the_member() {
        let declared = property_holding(
            ValueDeclaration::Members(IndexMap::from_iter([(
                name("street"),
                MemberDeclaration::Property(property_value(written(BROKEN))),
            )])),
            SubAttributes::default(),
        );

        assert_refused_at(refusal(declared), site("temperature", &[], &["street"]));
    }

    #[test]
    fn a_part_of_a_list_form_value_that_cannot_be_compiled_is_refused_naming_the_attribute() {
        let declared = property_holding(ValueDeclaration::Parts(vec![ValuePart::Template(source(BROKEN))]), SubAttributes::default());

        assert_refused_at(refusal(declared), temperature());
    }

    #[test]
    fn a_language_entry_that_cannot_be_compiled_is_refused_naming_the_attribute_declaring_it() {
        let english = LanguageKey::new("en").unwrap();
        let map = AttributeDeclaration::LanguageProperty(
            LanguagePropertyDeclaration::builder()
                .reading(LanguageMapReading::V4)
                .value(LanguageValue::Map(IndexMap::from_iter([(english, written(BROKEN))])))
                .build(),
        );
        let whole = AttributeDeclaration::LanguageProperty(
            LanguagePropertyDeclaration::builder()
                .reading(LanguageMapReading::V4)
                .value(LanguageValue::Whole(written(BROKEN)))
                .build(),
        );

        assert_refused_at(refusal(map), temperature());
        assert_refused_at(refusal(whole), temperature());
    }

    #[test]
    fn the_value_of_every_other_attribute_type_that_cannot_be_compiled_is_refused_naming_the_attribute() {
        let geo = AttributeDeclaration::GeoProperty(
            GeoPropertyDeclaration::builder()
                .value(GeoPropertyValue::new(
                    written(BROKEN),
                    GeometryTarget::Preserve,
                    GeometryPolicy::default(),
                    CoordinateReading::V4,
                ))
                .build(),
        );
        let vocab = AttributeDeclaration::VocabProperty(
            VocabPropertyDeclaration::builder()
                .value(VocabPropertyValue::V4 {
                    value: written(BROKEN),
                    reading: IdentifierReading::Iri,
                })
                .build(),
        );
        let list = AttributeDeclaration::ListProperty(
            ListPropertyDeclaration::builder()
                .value(ListPropertyValue::new(written(BROKEN), ListConversion::AsRead, GeometryPolicy::default()))
                .build(),
        );
        let json = AttributeDeclaration::JsonProperty(
            JsonPropertyDeclaration::builder()
                .value(JsonPropertyValue::new(written(BROKEN), JsonConversion::Json))
                .build(),
        );

        for declared in [geo, vocab, list, json] {
            assert_refused_at(refusal(declared), temperature());
        }
    }

    #[test]
    fn a_relationship_object_that_cannot_be_compiled_is_refused_naming_the_attribute() {
        let relationship = AttributeDeclaration::Relationship(RelationshipDeclaration::builder().object(RelationshipObjects::One(broken_uri())).build());
        let list_template = AttributeDeclaration::ListRelationship(
            ListRelationshipDeclaration::builder()
                .object_list(ObjectListDeclaration::Template(broken_uri()))
                .build(),
        );
        let each_object = AttributeDeclaration::ListRelationship(
            ListRelationshipDeclaration::builder()
                .object_list(ObjectListDeclaration::Each {
                    items: ItemSource::V4Tokens(vec1![source("{{ owners }}")]),
                    object: broken_uri(),
                })
                .build(),
        );
        let each_items = AttributeDeclaration::ListRelationship(
            ListRelationshipDeclaration::builder()
                .object_list(ObjectListDeclaration::Each {
                    items: ItemSource::V4Tokens(vec1![source(BROKEN)]),
                    object: uri_template("urn:ngsi-ld:O:{{ item }}"),
                })
                .build(),
        );

        for declared in [relationship, list_template, each_object, each_items] {
            assert_refused_at(refusal(declared), temperature());
        }
    }

    #[test]
    fn the_first_template_that_cannot_be_compiled_is_the_one_reported() {
        let broken_qualifier = Qualifiers::new(None, Some(qualifier(BROKEN)), None);
        let both = AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(property_value(written("{{ t }}")))
                .qualifiers(broken_qualifier)
                .sub_attributes(SubAttributes::from_iter([(
                    name("accuracy"),
                    AttributeInstances::Single(Box::new(property(BROKEN))),
                )]))
                .build(),
        );
        let two_attributes = attributes(vec![("humidity", single(property(BROKEN))), ("temperature", single(property(BROKEN)))]);

        assert_refused_at(refusal(both), site("temperature", &["observedAt"], &[]));
        assert_refused_at(compile_all(&two_attributes).0.err().unwrap(), site("humidity", &[], &[]));
    }

    #[test]
    fn a_compiler_locates_a_site_in_the_document_it_compiles() {
        let mut runner = TemplateRunner::new();
        let compiler = DeclarationCompiler::new(&mut runner, document(), None, NAMESPACES);

        assert_eq!(compiler.location(TemplateSite::Scope), TemplateLocation::new(document(), TemplateSite::Scope));
    }

    #[test]
    fn a_template_compiled_at_a_site_reads_into_the_compiler_and_a_refused_one_reads_nothing() {
        let mut runner = TemplateRunner::new();
        let mut compiler = DeclarationCompiler::new(&mut runner, document(), None, NAMESPACES);

        let accepted = compiler.template(&source("{{ a }}"), TemplateSite::ExpiresAt).unwrap();
        let refused = compiler.template(&source(BROKEN), TemplateSite::Each);

        assert_eq!(accepted, compiled("{{ a }}", TemplateSite::ExpiresAt));
        assert_refused_at(refused.unwrap_err(), TemplateSite::Each);
        assert_eq!(compiler.into_reads().0, keys(&["a"]));
    }

    #[test]
    fn the_items_of_an_each_list_are_compiled_at_the_site_given() {
        let mut runner = TemplateRunner::new();
        let mut compiler = DeclarationCompiler::new(&mut runner, document(), None, NAMESPACES);

        let items = compiler
            .item_source(&ItemSource::V4Tokens(vec1![source("{{ a }}"), source("{{ b }}")]), &TemplateSite::Each)
            .unwrap();

        assert_eq!(
            items,
            ItemSource::V4Tokens(vec1![compiled("{{ a }}", TemplateSite::Each), compiled("{{ b }}", TemplateSite::Each)])
        );
        assert_eq!(compiler.into_reads().0, keys(&["a", "b"]));
    }

    #[test]
    fn a_uri_template_compiled_at_a_site_reads_into_the_compiler() {
        let mut runner = TemplateRunner::new();
        let mut compiler = DeclarationCompiler::new(&mut runner, document(), None, NAMESPACES);

        let uri = compiler.uri(&uri_template("urn:ngsi-ld:T:{{ code }}"), TemplateSite::EntityName).unwrap();

        assert_eq!(uri, compiled_uri("urn:ngsi-ld:T:{{ code }}", TemplateSite::EntityName));
        assert_eq!(compiler.into_reads().0, keys(&["code"]));
    }
}
