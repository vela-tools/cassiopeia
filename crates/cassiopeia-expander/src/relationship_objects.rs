use crate::{error::ExpanderError, expansion_losses::ExpansionLosses, id_error::IdError, lost_object::ObjectLoss};
use cassiopeia_ir::{
    entity_site::EntitySite,
    instance_index::InstanceIndex,
    path_step::PathStep,
    relationship_key::RelationshipKey,
    relationship_object::RelationshipObject,
    relationship_path::RelationshipPath,
    sited::Sited,
};
use cassiopeia_mapping::{
    compiled::compiled_entity_template::CompiledEntityTemplate,
    document::{
        attribute_declaration::{AttributeDeclaration, SubAttributes},
        attribute_instances::AttributeInstances,
        object_list_declaration::ObjectListDeclaration,
        relationship_objects::RelationshipObjects,
        template_form::Compiled,
    },
    each_items::each_items,
    instance_key::InstanceKey,
    template::{
        resolver::TemplateResolver,
        template_input::TemplateInput,
        template_namespaces::TemplateNamespaces,
        uri::{compiled_uri_template::CompiledUriTemplate, uri_failure::UriFailure},
    },
};
use cassiopeia_ngsi_ld::entity::{dataset_reference::DatasetReference, name::NameBuf, ngsi_ld_uri::NgsiLdUri};
use vec1::Vec1;

/// The rendering of the relationship objects one entity holds, against the record that produced it,
/// and the item of a declaration's `each` the objects of one instance are rendered for.
#[derive(Clone, Copy)]
pub(crate) struct ObjectRendering<'a> {
    /// The resolver every object template is rendered with.
    pub(crate) resolver: &'a TemplateResolver,
    /// The record, its run variables and the identifiers of the record's entities.
    pub(crate) input: TemplateInput<'a>,
    /// The entity holding the relationships, which a lost object is recorded against.
    pub(crate) holder: &'a NgsiLdUri,
    /// The entity template, and the item of its `each`, that produced the holder, for a mapping
    /// format v5 document: the entity a lost link or object is named beneath.
    pub(crate) site: Option<&'a EntitySite>,
    /// Where a lost object is recorded.
    pub(crate) losses: &'a ExpansionLosses,
}

impl ObjectRendering<'_> {
    /// The relationship at `path`, named beneath the entity holding it.
    fn sited(&self, path: RelationshipPath) -> Sited<RelationshipPath> {
        // A lost link or object outlives the template and record the site was read from; this runs
        // only for a relationship that lost something.
        Sited::new(self.site.cloned(), path)
    }

    /// Runs `render` with the rendering of every instance `declaration` gives: this one, or, for a
    /// declaration with `each`, one per item, binding the item, in the order of the items.
    ///
    /// An item naming the dataset an earlier item of the declaration named is a later instance of
    /// that dataset, which is dropped and reported where the instances are written (ETSI GS CIM 009
    /// v1.9.1 clause 4.5.5), so nothing is minted for it and the earlier instance keeps its own
    /// objects alone. An `each` that fails to render gives no instance, which is reported where the
    /// declaration's value is resolved, so it mints nothing and records no loss here.
    fn per_instance(
        &self,
        declaration: &AttributeDeclaration<Compiled>,
        key: impl Fn(&AttributeDeclaration<Compiled>, &TemplateResolver, TemplateInput<'_>) -> Option<InstanceKey>,
        mut render: impl FnMut(ObjectRendering<'_>) -> Result<(), ExpanderError>,
    ) -> Result<(), ExpanderError> {
        let Some(items) = declaration.each() else {
            return render(*self);
        };
        let Ok(items) = each_items(self.resolver, items, self.input) else {
            return Ok(());
        };
        let mut named: Vec<DatasetReference> = Vec::with_capacity(items.len());
        for (_, item) in &items {
            let rendering = ObjectRendering {
                input: self.input.with_item(item),
                ..*self
            };
            if let Some(InstanceKey::Instance(dataset)) = key(declaration, rendering.resolver, rendering.input) {
                if named.contains(&dataset) {
                    continue;
                }
                named.push(dataset);
            }
            render(rendering)?;
        }
        Ok(())
    }

    /// The objects of every relationship `template` declares, top-level, per instance and nested,
    /// each under the key its relationship stores it by.
    ///
    /// A relationship whose object renders nothing names no entity and is left out, as is one whose
    /// object template fails to render, which is recorded as a lost link of the entity. Any other
    /// failure fails the entity.
    ///
    /// # Errors
    /// Returns [`ExpanderError::Id`] when an object is no URI the pipeline can carry.
    pub(crate) fn objects(&self, template: &CompiledEntityTemplate) -> Result<Vec<RelationshipObject>, ExpanderError> {
        let mut objects = Vec::new();
        for (name, instances) in template.attributes() {
            match instances {
                AttributeInstances::Single(declaration) => {
                    // Each object owns its key, which outlives the mapping the name is borrowed from.
                    let plain = || RelationshipKey::Path(RelationshipPath::flat(name.clone()));
                    self.per_instance(declaration, InstanceKey::named_by, |rendering| {
                        rendering.declared_under(name, declaration, &|| PathStep::new(name.clone()), &plain, &mut objects)
                    })?;
                }
                AttributeInstances::Multiple(declarations) => {
                    // A multi-attribute relationship (ETSI GS CIM 009 v1.9.1 clause 4.5.5) records each
                    // object under the instance that names it, so the instance boundaries reach the
                    // transformer intact however many objects an instance gives.
                    for (index, declaration) in declarations.iter().enumerate() {
                        // Each object owns its key, which outlives the mapping the name is borrowed from.
                        let plain = || RelationshipKey::Instance {
                            attribute: name.clone(),
                            index: InstanceIndex::from(index),
                        };
                        let step = || PathStep::of_instance(name.clone(), InstanceIndex::from(index));
                        self.per_instance(declaration, InstanceKey::named_by, |rendering| {
                            rendering.declared_under(name, declaration, &step, &plain, &mut objects)
                        })?;
                    }
                }
            }
        }

        // An entity template that declares a nested relationship renders its objects too, under a
        // multi-segment path (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2 with 4.5.3). The gate keeps this
        // walk off the hot path for the common template that declares none.
        // Each instance of a multi-attribute declares its own sub-attributes, so the walk descends
        // each instance under a path that names it (clause 4.5.5).
        if *template.has_nested_relationships() {
            for (name, instances) in template.attributes() {
                // The walk owns the path it extends, which the objects beneath it are keyed by.
                match instances {
                    AttributeInstances::Single(declaration) => self.per_instance(declaration, InstanceKey::named_by, |rendering| {
                        match rendering.root(PathStep::new(name.clone()), declaration) {
                            Some(path) => rendering.nested(&path, declaration.sub_attributes(), &mut objects),
                            None => Ok(()),
                        }
                    })?,
                    AttributeInstances::Multiple(declarations) => {
                        for (index, declaration) in declarations.iter().enumerate() {
                            self.per_instance(declaration, InstanceKey::named_by, |rendering| {
                                match rendering.root(PathStep::of_instance(name.clone(), InstanceIndex::from(index)), declaration) {
                                    Some(path) => rendering.nested(&path, declaration.sub_attributes(), &mut objects),
                                    None => Ok(()),
                                }
                            })?;
                        }
                    }
                }
            }
        }
        Ok(objects)
    }

    /// The path the relationships nested beneath the top-level `declaration`, reached by `step`,
    /// are keyed under, or `None` when the record names no instance of it that can be written.
    ///
    /// A declaration keyed by the `datasetId` each record renders gives one instance per dataset its
    /// records name, each with its own sub-attributes, so the objects nested beneath it are keyed
    /// under the dataset this record names (ETSI GS CIM 009 v1.9.1 clause 4.5.5), and the objects of
    /// the records naming another dataset never reach this one's instance. An instance whose
    /// `datasetId` names no dataset is dropped, and nothing beneath it is minted.
    fn root(&self, step: PathStep, declaration: &AttributeDeclaration<Compiled>) -> Option<RelationshipPath> {
        let step = match InstanceKey::named_by(declaration, self.resolver, self.input) {
            None => step,
            Some(InstanceKey::Instance(dataset)) => step.in_dataset(dataset),
            Some(InstanceKey::Unwritable) => return None,
        };
        Some(RelationshipPath::from_steps(Vec1::new(step)))
    }

    /// Records the objects of the top-level relationship `declaration` of the attribute `name`, under
    /// the key its relationship stores them by: the key `plain` builds, or, for a declaration keyed
    /// by the `datasetId` each record renders, the path `step` reaches the declaration by, into the
    /// instance this record names.
    ///
    /// A declaration keyed by `datasetId` gives one instance per dataset its records name, so a
    /// relationship's objects are told apart by the dataset they were minted for as the instances of
    /// any other attribute are (ETSI GS CIM 009 v1.9.1 clause 4.5.5; clauses 4.5.3 and 4.5.22 for a
    /// `Relationship` and a `ListRelationship`), and the objects of the records naming another dataset
    /// never reach this one's instance. A record whose `datasetId` names no dataset names no instance
    /// that can be written, and the records that do not are ranked together, so their objects are
    /// minted under the key `plain` builds, which no instance naming a dataset uses: the transformer
    /// drops that instance and reports its `datasetId`, as it does a Property's.
    fn declared_under(
        &self,
        name: &NameBuf,
        declaration: &AttributeDeclaration<Compiled>,
        step: &dyn Fn() -> PathStep,
        plain: &dyn Fn() -> RelationshipKey,
        objects: &mut Vec<RelationshipObject>,
    ) -> Result<(), ExpanderError> {
        match InstanceKey::named_by(declaration, self.resolver, self.input) {
            None | Some(InstanceKey::Unwritable) => self.declared(name, declaration, plain, objects),
            Some(InstanceKey::Instance(dataset)) => {
                let path = RelationshipPath::from_steps(Vec1::new(step().in_dataset(dataset)));
                self.declared(name, declaration, &|| RelationshipKey::Path(path.clone()), objects)
            }
        }
    }

    /// Records the objects of the relationship `declaration`, a top-level attribute `name`, under
    /// the key `key` builds.
    fn declared(
        &self,
        name: &NameBuf,
        declaration: &AttributeDeclaration<Compiled>,
        key: &dyn Fn() -> RelationshipKey,
        objects: &mut Vec<RelationshipObject>,
    ) -> Result<(), ExpanderError> {
        // Built only for a lost link or object, which keeps its path past the mapping the name is
        // borrowed from.
        let path = || RelationshipPath::flat(name.clone());
        let rendered: Vec<NgsiLdUri> = match declaration {
            AttributeDeclaration::Relationship(relationship) => self.keep(self.objects_of(relationship.object(), &path), path)?.unwrap_or_default(),
            AttributeDeclaration::ListRelationship(relationship) => self.keep(self.list(relationship.object_list(), &path), path)?.unwrap_or_default(),
            AttributeDeclaration::Property(_)
            | AttributeDeclaration::GeoProperty(_)
            | AttributeDeclaration::LanguageProperty(_)
            | AttributeDeclaration::VocabProperty(_)
            | AttributeDeclaration::ListProperty(_)
            | AttributeDeclaration::JsonProperty(_) => Vec::new(),
        };
        objects.extend(rendered.into_iter().map(|object| RelationshipObject::new(key(), object)));
        Ok(())
    }

    /// Records the objects of every relationship declared as a sub-attribute beneath `path`, to any
    /// depth, each under its full path, which names the instance of every multi-attribute it passes
    /// and the dataset every item of an `each` it passes names.
    ///
    /// The walk descends every sub-attribute, since a Property sub-attribute may itself carry a
    /// nested relationship, and a nested relationship a further one.
    fn nested(&self, path: &RelationshipPath, sub_attributes: &SubAttributes<Compiled>, objects: &mut Vec<RelationshipObject>) -> Result<(), ExpanderError> {
        for (name, instances) in sub_attributes {
            match instances {
                AttributeInstances::Single(sub) => self.per_instance(sub, InstanceKey::named_beneath, |rendering| {
                    rendering.nested_declaration(&rendering.beneath(path, PathStep::new(name.clone()), sub), sub, objects)
                })?,
                AttributeInstances::Multiple(subs) => {
                    for (index, sub) in subs.iter().enumerate() {
                        self.per_instance(sub, InstanceKey::named_beneath, |rendering| {
                            let step = PathStep::of_instance(name.clone(), InstanceIndex::from(index));
                            rendering.nested_declaration(&rendering.beneath(path, step, sub), sub, objects)
                        })?;
                    }
                }
            }
        }
        Ok(())
    }

    /// The path one `step` beneath `path`, into the sub-attribute `sub`, and into the dataset the
    /// item this rendering binds names when `sub` has `each`.
    fn beneath(&self, path: &RelationshipPath, step: PathStep, sub: &AttributeDeclaration<Compiled>) -> RelationshipPath {
        // The child path owns its steps, since every object beneath it is keyed by it.
        match InstanceKey::named_beneath(sub, self.resolver, self.input) {
            Some(InstanceKey::Instance(dataset)) => path.push_step(step.in_dataset(dataset)),
            Some(InstanceKey::Unwritable) | None => path.push_step(step),
        }
    }

    /// Records the objects of `sub`, a sub-attribute reached by the path `child`, when it is a
    /// relationship, and of every relationship beneath it.
    fn nested_declaration(
        &self,
        child: &RelationshipPath,
        sub: &AttributeDeclaration<Compiled>,
        objects: &mut Vec<RelationshipObject>,
    ) -> Result<(), ExpanderError> {
        // A lost link or object keeps its own copy of the path, as the mapping declares it: a loss
        // beneath a dataset's instance is reported with the losses of every other dataset's.
        let child_path = || child.declared();
        let rendered = match sub {
            AttributeDeclaration::Relationship(relationship) => self.keep(self.objects_of(relationship.object(), &child_path), child_path)?.unwrap_or_default(),
            AttributeDeclaration::ListRelationship(relationship) => {
                self.keep(self.list(relationship.object_list(), &child_path), child_path)?.unwrap_or_default()
            }
            AttributeDeclaration::Property(_)
            | AttributeDeclaration::GeoProperty(_)
            | AttributeDeclaration::LanguageProperty(_)
            | AttributeDeclaration::VocabProperty(_)
            | AttributeDeclaration::ListProperty(_)
            | AttributeDeclaration::JsonProperty(_) => Vec::new(),
        };
        objects.extend(
            rendered
                .into_iter()
                // Each object owns its key.
                .map(|object| RelationshipObject::new(RelationshipKey::Path(child.clone()), object)),
        );
        self.nested(child, sub.sub_attributes(), objects)
    }

    /// The objects a `Relationship`'s `object` renders, in order: the one template's object, or the
    /// objects each of several templates gives in a list position (see
    /// [`objects_in_list`](Self::objects_in_list)).
    fn objects_of(&self, objects: &RelationshipObjects<Compiled>, path: &dyn Fn() -> RelationshipPath) -> Result<Vec<NgsiLdUri>, IdError> {
        match objects {
            RelationshipObjects::One(template) => Ok(self.object(template, self.input, path)?.into_iter().collect()),
            RelationshipObjects::List(templates) => self.objects_in_lists(templates, path),
        }
    }

    /// The objects an `objectList` renders: the URIs one template, or each of several, gives in a
    /// list position, or one per item of a list, each item bound as `item`.
    fn list(&self, object_list: &ObjectListDeclaration<Compiled>, path: &dyn Fn() -> RelationshipPath) -> Result<Vec<NgsiLdUri>, IdError> {
        match object_list {
            ObjectListDeclaration::Template(template) => self.objects_in_list(template, path),
            ObjectListDeclaration::Elements(templates) => self.objects_in_lists(templates, path),
            ObjectListDeclaration::Each { items, object } => {
                let mut objects = Vec::new();
                for (_, item) in each_items(self.resolver, items, self.input).map_err(IdError::Template)? {
                    objects.extend(self.object(object, self.input.with_item(&item), path)?);
                }
                Ok(objects)
            }
        }
    }

    /// The objects each of `templates` gives in a list position, in order.
    ///
    /// # Errors
    /// Returns the errors of [`lose`](Self::lose).
    fn objects_in_lists(&self, templates: &[CompiledUriTemplate], path: &dyn Fn() -> RelationshipPath) -> Result<Vec<NgsiLdUri>, IdError> {
        let mut objects = Vec::new();
        for template in templates {
            objects.extend(self.objects_in_list(template, path)?);
        }
        Ok(objects)
    }

    /// The object `template` renders for `input`, or `None` when it renders nothing or is left out
    /// (see [`lose`](Self::lose)).
    ///
    /// # Errors
    /// Returns the errors of [`lose`](Self::lose).
    fn object(&self, template: &CompiledUriTemplate, input: TemplateInput<'_>, path: &dyn Fn() -> RelationshipPath) -> Result<Option<NgsiLdUri>, IdError> {
        match self.resolver.resolve_uri(template, input) {
            Ok(object) => Ok(object),
            Err(failure) => self.lose(failure, template, path).map(|()| None),
        }
    }

    /// The objects a template in a list position renders, in order: every one that is a URI, the
    /// others left out (see [`lose`](Self::lose)), or none when the template gives a value that is
    /// no text.
    ///
    /// # Errors
    /// Returns the errors of [`lose`](Self::lose).
    fn objects_in_list(&self, template: &CompiledUriTemplate, path: &dyn Fn() -> RelationshipPath) -> Result<Vec<NgsiLdUri>, IdError> {
        let texts = match self.resolver.resolve_uri_text_list(template, self.input) {
            Ok(texts) => texts,
            Err(failure) => return self.lose(failure, template, path).map(|()| Vec::new()),
        };
        texts
            .into_iter()
            .filter_map(|text| match NgsiLdUri::parse(text) {
                Ok(object) => Some(Ok(object)),
                Err(invalid) => self.lose(UriFailure::Invalid(invalid), template, path).err().map(Err),
            })
            .collect()
    }

    /// Records `failure`, of an object rendered from `template`, as a lost object of the
    /// relationship at `path` when it costs only that object.
    ///
    /// A mapping format v5 object that is no URI, or into which a value that is no text is inserted,
    /// costs only itself. A mapping format v4 target's identity is minted, so its failure costs the
    /// entity. A template's failure, and a section whose reading filter refuses its text, which is
    /// the failure of the section's template, cost the relationship (see [`keep`](Self::keep)).
    ///
    /// # Errors
    /// Returns the [`IdError`] `failure` is for `template` when it costs more than the object (see
    /// [`IdError::rendering`]).
    fn lose(&self, failure: UriFailure, template: &CompiledUriTemplate, path: &dyn Fn() -> RelationshipPath) -> Result<(), IdError> {
        match (failure, template.namespaces()) {
            (UriFailure::Invalid(invalid), TemplateNamespaces::Entities) => {
                self.losses
                    .objects
                    .record(&self.sited(path()), ObjectLoss::NotAUri, self.holder, invalid.text());
                Ok(())
            }
            (UriFailure::NotText { shape, .. }, TemplateNamespaces::Entities) => {
                self.losses
                    .objects
                    .record(&self.sited(path()), ObjectLoss::NotText, self.holder, &shape.to_string());
                Ok(())
            }
            (other @ (UriFailure::Template(_) | UriFailure::SectionRefused { .. }), TemplateNamespaces::Entities)
            | (
                other @ (UriFailure::Template(_) | UriFailure::SectionRefused { .. } | UriFailure::Invalid(_) | UriFailure::NotText { .. }),
                TemplateNamespaces::V4,
            ) => Err(IdError::rendering(other, template)),
        }
    }

    /// Keeps what rendering one relationship's objects gave, or nothing when its template failed to
    /// render, which is recorded under the relationship's `path` as a lost link of the entity.
    fn keep<T>(&self, rendered: Result<T, IdError>, path: impl FnOnce() -> RelationshipPath) -> Result<Option<T>, ExpanderError> {
        match rendered {
            Ok(rendered) => Ok(Some(rendered)),
            Err(IdError::Template(error)) => {
                self.losses.links.record(&self.sited(path()), self.holder, error);
                Ok(None)
            }
            Err(other @ (IdError::Absent { .. } | IdError::Uri { .. } | IdError::Unminted(_))) => Err(other.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        error::ExpanderError,
        expander_fixture::{ExpanderUnderTest, compiled_with_resolver, edges, expander, object_urns, record, urn, v5_expander},
        expansion_losses::ExpansionLosses,
        id_error::IdError,
        relationship_objects::ObjectRendering,
    };
    use cassiopeia_batch_sink::batch_sink::BatchSink;
    use cassiopeia_ir::{relationship_key::RelationshipKey, relationship_object::RelationshipObject, relationship_path::RelationshipPath};
    use cassiopeia_mapping::{
        document::entity_label::EntityLabel,
        template::{
            TemplateSource,
            error::{ResolutionFailure, TemplateError},
            input_reading::InputReading,
            runner::TemplateRunner,
            template_input::TemplateInput,
            template_namespaces::TemplateNamespaces,
            uri::uri_failure::UriFailure,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, invalid_uri::InvalidUri, name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::{path::Path, sync::Arc};

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).unwrap()
    }

    #[test]
    fn a_relationship_attribute_records_its_object_on_the_main_fragment() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "Station-{{ id }}" },
                attributes: {
                    refRoad: { source: "{{ road_id }}", type: "Relationship", target: { entity: "Road" } },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "road_id": 99}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(
            fragments[0].inner().objects(),
            &[RelationshipObject::new(
                RelationshipKey::Path(RelationshipPath::flat(name("refRoad"))),
                "urn:ngsi-ld:Road:99".parse::<NgsiLdUri>().unwrap()
            )]
        );
    }

    /// An `AirQualityObserved` mapping whose `refRoad` Relationship reads its target from `source`.
    fn road_expander(source: &str) -> ExpanderUnderTest {
        expander(
            &r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "Station-{{ id }}" },
                attributes: {
                    refRoad: { source: SOURCE, type: "Relationship", target: { entity: "Road" } },
                },
            }"#
            .replace("SOURCE", source),
        )
    }

    #[test]
    fn a_relationship_whose_composite_source_reads_a_missing_field_mints_no_link_and_keeps_the_entity() {
        let expander = road_expander(r#""Road-{{ road_id }}""#);

        let fragments = expander.expand(record(json!({"id": 1}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:AirQualityObserved:Station-1");
        assert_eq!(fragments[0].inner().objects(), &[]);
        assert_eq!(expander.lost_links(), []);
    }

    #[test]
    fn a_relationship_whose_list_form_source_has_an_absent_field_part_mints_no_link_and_keeps_the_entity() {
        let expander = road_expander(r#"["Road-", "{{ road_id }}"]"#);

        let fragments = expander.expand(record(json!({"id": 1, "road_id": null}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:AirQualityObserved:Station-1");
        assert_eq!(fragments[0].inner().objects(), &[]);
    }

    #[test]
    fn a_relationship_whose_list_form_source_has_every_field_part_present_links_the_joined_target() {
        let expander = road_expander(r#"["Road-", "{{ road_id }}"]"#);

        let fragments = expander.expand(record(json!({"id": 1, "road_id": 99}))).unwrap();

        assert_eq!(object_urns(&fragments[0]), ["urn:ngsi-ld:Road:Road-99"]);
    }

    #[test]
    fn a_relationship_with_instances_mints_one_object_per_instance() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Flight",
                identity: { entityName: "F-{{ id }}" },
                attributes: {
                    servesAirport: {
                        type: "Relationship",
                        target: { entity: "Airport" },
                        instances: [
                            { source: "{{ dep }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:departure" } } },
                            { source: "{{ arr }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:arrival" } } },
                        ],
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "dep": 535, "arr": 340}))).unwrap();

        assert_eq!(fragments.len(), 1);
        // Each object is recorded under the instance that minted it.
        assert_eq!(
            edges(&fragments[0]),
            [
                ("servesAirport#0".to_string(), "urn:ngsi-ld:Airport:535".to_string()),
                ("servesAirport#1".to_string(), "urn:ngsi-ld:Airport:340".to_string()),
            ]
        );
    }

    #[test]
    fn a_relationship_instance_with_an_empty_source_mints_nothing_and_the_others_keep_their_index() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Flight",
                identity: { entityName: "F-{{ id }}" },
                attributes: {
                    servesAirport: {
                        type: "Relationship",
                        target: { entity: "Airport" },
                        instances: [
                            { source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:departure" } } },
                            { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:via" } } },
                            { source: "{{ c }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:arrival" } } },
                        ],
                    },
                },
            }"#,
        );

        // The middle instance's foreign key `b` is absent in this record, so it mints no object.
        let fragments = expander.expand(record(json!({"id": 1, "a": 1, "c": 3}))).unwrap();

        assert_eq!(
            edges(&fragments[0]),
            [
                ("servesAirport#0".to_string(), "urn:ngsi-ld:Airport:1".to_string()),
                ("servesAirport#2".to_string(), "urn:ngsi-ld:Airport:3".to_string()),
            ]
        );
    }

    #[test]
    fn a_relationship_instance_whose_composite_source_reads_a_missing_field_mints_nothing_and_the_others_keep_their_index() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Flight",
                identity: { entityName: "F-{{ id }}" },
                attributes: {
                    servesAirport: {
                        type: "Relationship",
                        target: { entity: "Airport" },
                        instances: [
                            { source: "Airport-{{ dep }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:departure" } } },
                            { source: "Airport-{{ arr }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:arrival" } } },
                        ],
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "arr": 340}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(
            edges(&fragments[0]),
            [("servesAirport#1".to_string(), "urn:ngsi-ld:Airport:Airport-340".to_string())]
        );
    }

    #[test]
    fn a_list_relationship_with_instances_records_each_token_under_its_own_instance() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Route",
                identity: { entityName: "R-{{ id }}" },
                attributes: {
                    servesAirports: {
                        type: "ListRelationship",
                        target: { entity: "Airport" },
                        instances: [
                            { source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:departure" } } },
                            { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:arrival" } } },
                        ],
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "a": "1 2", "b": "3"}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(
            edges(&fragments[0]),
            [
                ("servesAirports#0".to_string(), "urn:ngsi-ld:Airport:1".to_string()),
                ("servesAirports#0".to_string(), "urn:ngsi-ld:Airport:2".to_string()),
                ("servesAirports#1".to_string(), "urn:ngsi-ld:Airport:3".to_string()),
            ]
        );
    }

    /// A `Route` whose `servesAirports` `ListRelationship` declares a departure instance read from
    /// `a` and an arrival instance read from `b` (ETSI GS CIM 009 v1.9.1 clause 4.5.5, EXAMPLE 19).
    fn route_instances_expander(source_a: &str) -> ExpanderUnderTest {
        let document = r#"{
            version: "v4",
            dataModel: "Route",
            identity: { entityName: "R-{{ id }}" },
            attributes: {
                servesAirports: {
                    type: "ListRelationship",
                    target: { entity: "Airport" },
                    instances: [
                        { source: "SOURCE_A", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:departure" } } },
                        { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:arrival" } } },
                    ],
                },
            },
        }"#;
        expander(&document.replace("SOURCE_A", source_a))
    }

    #[test]
    fn a_list_relationship_instance_drops_an_unmintable_token_and_the_next_instance_keeps_its_index() {
        let expander = route_instances_expander("{{ a }}");

        let fragments = expander.expand(record(json!({"id": 1, "a": "• 2", "b": "3 4"}))).unwrap();

        assert_eq!(
            edges(&fragments[0]),
            [
                ("servesAirports#0".to_string(), "urn:ngsi-ld:Airport:2".to_string()),
                ("servesAirports#1".to_string(), "urn:ngsi-ld:Airport:3".to_string()),
                ("servesAirports#1".to_string(), "urn:ngsi-ld:Airport:4".to_string()),
            ]
        );
    }

    #[test]
    fn a_list_relationship_instance_of_only_unmintable_tokens_mints_nothing_under_its_index() {
        let expander = route_instances_expander("{{ a }}");

        let fragments = expander.expand(record(json!({"id": 1, "a": "• ?", "b": "3"}))).unwrap();

        assert_eq!(edges(&fragments[0]), [("servesAirports#1".to_string(), "urn:ngsi-ld:Airport:3".to_string())]);
    }

    /// An unguarded `split` over a null field is a template failure, not an absent identifier.
    const FAILING_SPLIT: &str = r"{{ a | split(pat=' ') }}";

    #[test]
    fn a_failing_list_relationship_instance_template_drops_that_instance_and_records_the_failure() {
        let expander = route_instances_expander(FAILING_SPLIT);

        let fragments = expander.expand(record(json!({"id": 1, "a": null, "b": "3"}))).unwrap();

        assert_eq!(edges(&fragments[0]), [("servesAirports#1".to_string(), "urn:ngsi-ld:Airport:3".to_string())]);
        assert_eq!(expander.lost_links(), [("servesAirports".to_string(), "urn:ngsi-ld:Route:R-1".to_string(), 1)]);
    }

    #[test]
    fn a_failing_list_relationship_template_drops_the_link_keeps_the_entity_and_records_the_failure() {
        let expander = expander(&format!(
            r#"{{
                version: "v4",
                dataModel: "Route",
                identity: {{ entityName: "R-{{{{ id }}}}" }},
                attributes: {{ usesEquipment: {{ type: "ListRelationship", source: "{FAILING_SPLIT}", target: {{ entity: "Equipment" }} }} }},
            }}"#
        ));

        let fragments = expander.expand(record(json!({"id": 1, "a": null}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:Route:R-1");
        assert_eq!(fragments[0].inner().objects(), &[]);
        assert_eq!(expander.lost_links(), [("usesEquipment".to_string(), "urn:ngsi-ld:Route:R-1".to_string(), 1)]);
    }

    /// A `Thing` whose `refRoad` Relationship reads its target through `source`.
    fn thing_expander(source: &str) -> ExpanderUnderTest {
        expander(&format!(
            r#"{{
                version: "v4",
                dataModel: "Thing",
                identity: {{ entityName: "{{{{ id }}}}" }},
                attributes: {{
                    name: {{ source: "{{{{ name }}}}" }},
                    refRoad: {{ type: "Relationship", source: "{source}", target: {{ entity: "Road" }} }},
                }},
            }}"#
        ))
    }

    #[test]
    fn a_failing_relationship_source_template_drops_the_link_keeps_the_entity_and_records_the_failure() {
        let expander = thing_expander("{{ road | lower }}");

        let fragments = expander.expand(record(json!({"id": "B", "name": "Beta", "road": null}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:Thing:B");
        assert_eq!(fragments[0].inner().objects(), &[]);
        assert_eq!(expander.lost_links(), [("refRoad".to_string(), "urn:ngsi-ld:Thing:B".to_string(), 1)]);
    }

    #[test]
    fn a_relationship_source_resolving_to_nothing_drops_the_link_without_recording_a_failure() {
        let expander = thing_expander("{{ road }}");

        let fragments = expander.expand(record(json!({"id": "B", "name": "Beta", "road": null}))).unwrap();

        assert_eq!(fragments[0].inner().objects(), &[]);
        assert_eq!(expander.lost_links(), []);
    }

    #[test]
    fn every_entity_a_relationship_source_template_fails_for_is_counted_against_one_record() {
        let expander = thing_expander("{{ road | lower }}");

        expander.expand(record(json!({"id": "B", "road": null}))).unwrap();
        expander.expand(record(json!({"id": "C", "road": null}))).unwrap();
        let linked = expander.expand(record(json!({"id": "A", "road": "R1"}))).unwrap();

        assert_eq!(edges(&linked[0]), [("refRoad".to_string(), "urn:ngsi-ld:Road:r1".to_string())]);
        assert_eq!(expander.lost_links(), [("refRoad".to_string(), "urn:ngsi-ld:Thing:B".to_string(), 2)]);
    }

    #[test]
    fn a_failing_relationship_instance_template_drops_that_instance_and_the_others_keep_their_index() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Flight",
                identity: { entityName: "F-{{ id }}" },
                attributes: {
                    servesAirport: {
                        type: "Relationship",
                        target: { entity: "Airport" },
                        instances: [
                            { source: "{{ a | lower }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:departure" } } },
                            { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:role:arrival" } } },
                        ],
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "a": null, "b": "LJU"}))).unwrap();

        assert_eq!(edges(&fragments[0]), [("servesAirport#1".to_string(), "urn:ngsi-ld:Airport:LJU".to_string())]);
        assert_eq!(expander.lost_links(), [("servesAirport".to_string(), "urn:ngsi-ld:Flight:F-1".to_string(), 1)]);
    }

    /// A `Route` mapping whose `usesEquipment` `ListRelationship` reads its targets from `equipment`.
    fn route_equipment_expander(source: &str) -> ExpanderUnderTest {
        expander(&format!(
            r#"{{
                version: "v4",
                dataModel: "Route",
                identity: {{ entityName: "R-{{{{ id }}}}" }},
                attributes: {{
                    usesEquipment: {{ type: "ListRelationship", source: "{source}", target: {{ entity: "Equipment" }} }},
                }},
            }}"#
        ))
    }

    #[test]
    fn a_list_relationship_drops_an_unmintable_token_of_delimited_text_and_links_the_rest() {
        let expander = route_equipment_expander("{{ equipment }}");

        // `•` transliterates to `*`, which leaves no URN-safe character, so it names no target.
        let fragments = expander.expand(record(json!({"id": 1, "equipment": "744 • 777"}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:Route:R-1");
        assert_eq!(object_urns(&fragments[0]), ["urn:ngsi-ld:Equipment:744", "urn:ngsi-ld:Equipment:777"]);
    }

    #[test]
    fn a_list_relationship_drops_an_unmintable_array_element_and_links_the_rest() {
        let expander = route_equipment_expander("{{ equipment }}");

        let fragments = expander.expand(record(json!({"id": 1, "equipment": ["744", "?", "777"]}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:Route:R-1");
        assert_eq!(object_urns(&fragments[0]), ["urn:ngsi-ld:Equipment:744", "urn:ngsi-ld:Equipment:777"]);
    }

    #[test]
    fn a_list_relationship_whose_composite_source_reads_a_missing_field_mints_no_objects_and_keeps_the_entity() {
        let expander = route_equipment_expander("Eq-{{ equipment }}");

        let fragments = expander.expand(record(json!({"id": 1}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:Route:R-1");
        assert_eq!(fragments[0].inner().objects(), &[]);
    }

    /// The objects the `ListRelationship` reading `source` gives for a record whose `equipment` is
    /// `equipment`.
    fn list_targets(source: &str, equipment: &Value) -> Vec<String> {
        let fragments = route_equipment_expander(source)
            .expand(record(json!({ "id": 1, "equipment": equipment })))
            .unwrap();

        object_urns(&fragments[0])
    }

    #[test]
    fn the_tokens_filter_gives_the_objects_a_list_relationship_reads_from_its_source() {
        for equipment in [
            json!("744 777"),
            json!("744,777"),
            json!(" 744 ,, 777 "),
            json!("744,  ,777"),
            json!("744 • 777"),
            json!(" , "),
            json!(["a b", "c"]),
            json!(["744", 320, null, true]),
            json!(["744", "?", "777"]),
            json!(320),
            json!(null),
        ] {
            let read = list_targets("{{ equipment }}", &equipment);
            assert_eq!(list_targets("{{ equipment | tokens }}", &equipment), read, "{equipment}");
            assert_eq!(
                list_targets("{% if id %}{{ equipment | tokens }}{% endif %}", &equipment),
                read,
                "{equipment} through Tera"
            );
        }
    }

    #[test]
    fn a_nested_relationship_sub_attribute_mints_an_object_under_a_two_segment_path() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Movie",
                identity: { entityName: "M-{{ id }}" },
                attributes: {
                    hasLeadActor: {
                        type: "Relationship",
                        target: { entity: "Person" },
                        source: "{{ actor }}",
                        properties: {
                            playsCharacter: { type: "Relationship", target: { entity: "Character" }, source: "{{ character }}" },
                            billingOrder: { source: "{{ order }}" },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander
            .expand(record(json!({"id": 1, "actor": 31, "character": "JackSparrow", "order": 0})))
            .unwrap();
        let edges = edges(&fragments[0]);

        // The top-level relationship, plus the nested one under a two-segment path; the nested Property
        // (billingOrder) mints no edge.
        assert!(edges.contains(&("hasLeadActor".to_string(), "urn:ngsi-ld:Person:31".to_string())));
        assert!(edges.contains(&("hasLeadActor.playsCharacter".to_string(), "urn:ngsi-ld:Character:JackSparrow".to_string())));
        assert_eq!(edges.len(), 2);
    }

    #[test]
    fn a_nested_list_relationship_sub_attribute_mints_one_object_per_token() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Movie",
                identity: { entityName: "M-{{ id }}" },
                attributes: {
                    directedBy: {
                        type: "Relationship",
                        target: { entity: "Person" },
                        source: "{{ director }}",
                        properties: {
                            knownFor: { type: "ListRelationship", target: { entity: "Movie" }, source: "{{ films }}" },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "director": 5, "films": "10 20"}))).unwrap();
        let edges = edges(&fragments[0]);

        assert!(edges.contains(&("directedBy.knownFor".to_string(), "urn:ngsi-ld:Movie:10".to_string())));
        assert!(edges.contains(&("directedBy.knownFor".to_string(), "urn:ngsi-ld:Movie:20".to_string())));
    }

    #[test]
    fn a_relationship_nested_two_levels_deep_mints_a_three_segment_path() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "A",
                identity: { entityName: "A-{{ id }}" },
                attributes: {
                    b: {
                        type: "Relationship",
                        target: { entity: "B" },
                        source: "{{ b }}",
                        properties: {
                            c: {
                                type: "Relationship",
                                target: { entity: "C" },
                                source: "{{ c }}",
                                properties: {
                                    d: { type: "Relationship", target: { entity: "D" }, source: "{{ d }}" },
                                },
                            },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "b": 1, "c": 2, "d": 3}))).unwrap();
        let edges = edges(&fragments[0]);

        assert!(edges.contains(&("b.c.d".to_string(), "urn:ngsi-ld:D:3".to_string())));
    }

    #[test]
    fn a_nested_relationship_with_an_absent_source_mints_nothing() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Movie",
                identity: { entityName: "M-{{ id }}" },
                attributes: {
                    hasLeadActor: {
                        type: "Relationship",
                        target: { entity: "Person" },
                        source: "{{ actor }}",
                        properties: {
                            playsCharacter: { type: "Relationship", target: { entity: "Character" }, source: "{{ character }}" },
                        },
                    },
                },
            }"#,
        );

        // The nested relationship's foreign key `character` is absent, so it mints nothing; the
        // top-level relationship still mints its object.
        let fragments = expander.expand(record(json!({"id": 1, "actor": 31}))).unwrap();

        assert_eq!(edges(&fragments[0]), vec![("hasLeadActor".to_string(), "urn:ngsi-ld:Person:31".to_string())]);
    }

    #[test]
    fn a_nested_relationship_whose_source_fails_to_render_drops_only_that_link_and_records_it_under_its_path() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Movie",
                identity: { entityName: "M-{{ id }}" },
                attributes: {
                    hasLeadActor: {
                        type: "Relationship",
                        target: { entity: "Person" },
                        source: "{{ actor }}",
                        properties: {
                            playsCharacter: { type: "Relationship", target: { entity: "Character" }, source: "{{ character | lower }}" },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "actor": 31, "character": null}))).unwrap();

        assert_eq!(edges(&fragments[0]), vec![("hasLeadActor".to_string(), "urn:ngsi-ld:Person:31".to_string())]);
        assert_eq!(
            expander.lost_links(),
            [("hasLeadActor.playsCharacter".to_string(), "urn:ngsi-ld:Movie:M-1".to_string(), 1)]
        );
    }

    /// A sensor whose readings each name the dataset they come from, each measured by a device.
    const DATASET_READINGS: &str = r#"{
        version: "v5",
        entities: {
            sensor: {
                id: "urn:ngsi-ld:Sensor:{{ id }}",
                type: "Sensor",
                reading: {
                    value: "{{ v }}",
                    observedAt: "{{ time }}",
                    datasetId: "{{ dataset }}",
                    measuredBy: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ device | lower }}" },
                },
            },
        },
    }"#;

    #[test]
    fn a_relationship_nested_beneath_a_declaration_keyed_by_dataset_id_mints_under_the_dataset_its_record_names() {
        let expander = v5_expander(DATASET_READINGS);
        let reading = |dataset: Value| json!({"id": 1, "v": 2, "time": "2026-03-01T10:00:00Z", "dataset": dataset, "device": "D1"});

        let named = expander.expand(record(reading(json!("urn:ngsi-ld:Dataset:a.b")))).unwrap();
        let default = expander.expand(record(reading(Value::Null))).unwrap();

        assert_eq!(
            edges(&named[0]),
            [("reading{urn:ngsi-ld:Dataset:a.b}.measuredBy".to_string(), "urn:ngsi-ld:Device:d1".to_string())]
        );
        assert_eq!(
            edges(&default[0]),
            [("reading{@none}.measuredBy".to_string(), "urn:ngsi-ld:Device:d1".to_string())]
        );
    }

    #[test]
    fn a_relationship_nested_beneath_an_instance_whose_dataset_id_names_no_dataset_mints_nothing() {
        let expander = v5_expander(DATASET_READINGS);

        let fragments = expander
            .expand(record(
                json!({"id": 1, "v": 2, "time": "2026-03-01T10:00:00Z", "dataset": "gfs model", "device": 5}),
            ))
            .unwrap();

        assert_eq!(edges(&fragments[0]), Vec::<(String, String)>::new());
        assert_eq!(expander.lost_links(), Vec::<(String, String, u64)>::new());
    }

    #[test]
    fn a_lost_link_beneath_a_dataset_s_instance_is_recorded_under_the_declared_path() {
        let expander = v5_expander(DATASET_READINGS);

        let fragments = expander
            .expand(record(
                json!({"id": 1, "v": 2, "time": "2026-03-01T10:00:00Z", "dataset": "urn:ngsi-ld:Dataset:a", "device": 5}),
            ))
            .unwrap();

        assert_eq!(edges(&fragments[0]), Vec::<(String, String)>::new());
        assert_eq!(
            expander.lost_links(),
            [("sensor.reading.measuredBy".to_string(), "urn:ngsi-ld:Sensor:1".to_string(), 1)]
        );
    }

    /// A forecast whose relationships are observed, each under the dataset its record names, beside
    /// one under a literal dataset.
    const DATASET_RELATIONSHIPS: &str = r#"{
        version: "v5",
        entities: {
            forecast: {
                id: "urn:ngsi-ld:WeatherForecast:{{ id }}",
                type: "WeatherForecast",
                measuredBy: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ device }}", datasetId: "{{ dataset }}", observedAt: "{{ time }}" },
                calibratedBy: {
                    type: "ListRelationship",
                    objectList: ["urn:ngsi-ld:Device:{{ a }}", "urn:ngsi-ld:Device:{{ b }}"],
                    datasetId: "{{ dataset }}",
                    observedAt: "{{ time }}",
                },
                servedBy: { type: "Relationship", object: "urn:ngsi-ld:Line:{{ line }}", datasetId: "urn:ngsi-ld:Dataset:fixed", observedAt: "{{ time }}" },
            },
        },
    }"#;

    #[test]
    fn a_relationship_keyed_by_dataset_id_mints_its_objects_under_the_dataset_its_record_names_as_a_list_relationship_does() {
        let expander = v5_expander(DATASET_RELATIONSHIPS);
        let reading = |dataset: Value| json!({"id": 1, "time": "2026-03-01T10:00:00Z", "dataset": dataset, "device": "d1", "a": "A", "b": "B", "line": "L"});

        let named = expander.expand(record(reading(json!("urn:ngsi-ld:Dataset:a.b")))).unwrap();
        let default = expander.expand(record(reading(Value::Null))).unwrap();

        // A relationship under a literal `datasetId` is no instance a record names, so it is minted
        // under its attribute alone.
        assert_eq!(
            edges(&named[0]),
            [
                ("measuredBy{urn:ngsi-ld:Dataset:a.b}".to_string(), "urn:ngsi-ld:Device:d1".to_string()),
                ("calibratedBy{urn:ngsi-ld:Dataset:a.b}".to_string(), "urn:ngsi-ld:Device:A".to_string()),
                ("calibratedBy{urn:ngsi-ld:Dataset:a.b}".to_string(), "urn:ngsi-ld:Device:B".to_string()),
                ("servedBy".to_string(), "urn:ngsi-ld:Line:L".to_string()),
            ]
        );
        assert_eq!(
            edges(&default[0]),
            [
                ("measuredBy{@none}".to_string(), "urn:ngsi-ld:Device:d1".to_string()),
                ("calibratedBy{@none}".to_string(), "urn:ngsi-ld:Device:A".to_string()),
                ("calibratedBy{@none}".to_string(), "urn:ngsi-ld:Device:B".to_string()),
                ("servedBy".to_string(), "urn:ngsi-ld:Line:L".to_string()),
            ]
        );
    }

    #[test]
    fn a_relationship_keyed_by_a_dataset_id_naming_no_dataset_mints_under_its_attribute_for_the_transformer_to_drop_and_report() {
        let expander = v5_expander(DATASET_RELATIONSHIPS);

        let fragments = expander
            .expand(record(
                json!({"id": 1, "time": "2026-03-01T10:00:00Z", "dataset": "gfs model", "device": "d1", "a": "A", "b": "B", "line": "L"}),
            ))
            .unwrap();

        assert_eq!(
            edges(&fragments[0]),
            [
                ("measuredBy".to_string(), "urn:ngsi-ld:Device:d1".to_string()),
                ("calibratedBy".to_string(), "urn:ngsi-ld:Device:A".to_string()),
                ("calibratedBy".to_string(), "urn:ngsi-ld:Device:B".to_string()),
                ("servedBy".to_string(), "urn:ngsi-ld:Line:L".to_string()),
            ]
        );
        assert_eq!(expander.lost_links(), Vec::<(String, String, u64)>::new());
    }

    #[test]
    fn a_relationship_instance_keyed_by_dataset_id_mints_under_its_index_and_the_dataset_its_record_names() {
        let expander = v5_expander(
            r#"{
                version: "v5",
                entities: {
                    forecast: {
                        id: "urn:ngsi-ld:WeatherForecast:{{ id }}",
                        type: "WeatherForecast",
                        measuredBy: [
                            { type: "Relationship", object: "urn:ngsi-ld:Device:{{ fixed }}", datasetId: "urn:ngsi-ld:Dataset:fixed" },
                            { type: "Relationship", object: "urn:ngsi-ld:Device:{{ device }}", datasetId: "{{ dataset }}", observedAt: "{{ time }}" },
                        ],
                    },
                },
            }"#,
        );

        let fragments = expander
            .expand(record(
                json!({"id": 1, "time": "2026-03-01T10:00:00Z", "dataset": "urn:ngsi-ld:Dataset:gfs", "device": "d1", "fixed": "f"}),
            ))
            .unwrap();

        assert_eq!(
            edges(&fragments[0]),
            [
                ("measuredBy#0".to_string(), "urn:ngsi-ld:Device:f".to_string()),
                ("measuredBy#1{urn:ngsi-ld:Dataset:gfs}".to_string(), "urn:ngsi-ld:Device:d1".to_string()),
            ]
        );
    }

    /// A mapping format v5 sensor whose `measuredBy` object reads its device through a section that
    /// reads it as an integer.
    const SECTIONS: &str = r#"{
        version: "v5",
        entities: {
            sensor: {
                id: "urn:ngsi-ld:Sensor:{{ id }}",
                type: "Sensor",
                measuredBy: { type: "Relationship", object: "urn:ngsi-ld:Device:{% filter as_integer %}{{ device | safe }}{% endfilter %}" },
            },
        },
    }"#;

    #[test]
    fn an_object_whose_section_refuses_its_text_loses_the_relationship_and_keeps_the_entity() {
        let expander = v5_expander(SECTIONS);

        let fragments = expander.expand(record(json!({"id": 1, "device": "abc"}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(edges(&fragments[0]), Vec::<(String, String)>::new());
        assert_eq!(
            expander.lost_links(),
            [("sensor.measuredBy".to_string(), "urn:ngsi-ld:Sensor:1".to_string(), 1)]
        );
    }

    #[test]
    fn an_object_whose_section_reads_its_text_inserts_what_the_section_read() {
        let expander = v5_expander(SECTIONS);

        let fragments = expander.expand(record(json!({"id": 1, "device": " 42 "}))).unwrap();

        assert_eq!(edges(&fragments[0]), [("measuredBy".to_string(), "urn:ngsi-ld:Device:42".to_string())]);
    }

    #[test]
    fn a_mapping_without_nested_relationships_reports_false_and_mints_only_the_flat_edge() {
        let document = r#"{
            version: "v4",
            dataModel: "Station",
            identity: { entityName: "S-{{ id }}" },
            attributes: { refRoad: { source: "{{ road }}", type: "Relationship", target: { entity: "Road" } } },
        }"#;
        let (mapping, _) = compiled_with_resolver(document);
        assert!(!mapping.entities()[0].has_nested_relationships());
        let expander = expander(document);

        let fragments = expander.expand(record(json!({"id": 1, "road": 9}))).unwrap();

        assert_eq!(edges(&fragments[0]), vec![("refRoad".to_string(), "urn:ngsi-ld:Road:9".to_string())]);
    }

    /// A relationship source that failed to render for the record.
    fn failure() -> TemplateError {
        TemplateError {
            location: TemplateLocation::new(
                Arc::from(Path::new("building.json5")),
                TemplateSite::Attribute(AttributePath::top_level(name("owner"))),
            ),
            failure: Box::new(ResolutionFailure::Decode {
                template: TemplateSource::new("{{ owners | split(pat=' ') }}"),
                source: serde_json::from_str::<Value>("[").unwrap_err(),
            }),
        }
    }

    /// What keeping one rendered link left behind.
    struct Kept {
        /// What the link kept, or why the record failed.
        kept: Result<Option<u8>, ExpanderError>,
        /// Every lost link, as its dotted path and the entity that lost it.
        lost: Vec<(String, String)>,
    }

    /// Keeps `rendered` for a record of the `Building:A` entity, which holds the link.
    fn keep(rendered: Result<u8, IdError>) -> Kept {
        let resolver = TemplateRunner::new().resolver();
        let record = json!({});
        let variables = InputReading::none();
        let losses = ExpansionLosses::new();
        let holder: NgsiLdUri = "urn:ngsi-ld:Building:A".parse().unwrap();
        let rendering = ObjectRendering {
            resolver: &resolver,
            input: TemplateInput::new(&record, &variables),
            holder: &holder,
            site: None,
            losses: &losses,
        };

        let kept = rendering.keep(rendered, || RelationshipPath::flat(name("owner")));
        let lost = BatchSink::from(losses.links)
            .into_entries()
            .map(|(path, lost)| (path.declaration.to_string(), lost.entity.to_string()))
            .collect();
        Kept { kept, lost }
    }

    /// No link lost.
    const NO_LOSS: [(String, String); 0] = [];

    #[test]
    fn a_rendered_link_is_kept() {
        let Kept { kept, lost } = keep(Ok(7));

        assert_eq!(kept.unwrap(), Some(7));
        assert_eq!(lost, NO_LOSS);
    }

    #[test]
    fn a_link_whose_source_fails_to_render_is_dropped_and_recorded_under_its_path() {
        let Kept { kept, lost } = keep(Err(IdError::Template(failure())));

        assert_eq!(kept.unwrap(), None);
        assert_eq!(lost, [("owner".to_owned(), "urn:ngsi-ld:Building:A".to_owned())]);
    }

    #[test]
    fn a_link_that_is_no_uri_fails_the_entity_being_built_without_a_lost_link() {
        let Kept { kept, lost } = keep(Err(IdError::Uri {
            location: Box::new(TemplateLocation::new(Arc::from(Path::new("m.json5")), TemplateSite::Id)),
            failure: UriFailure::Invalid(InvalidUri::NotAbsolute { text: Box::from("owner 1") }),
        }));

        assert!(matches!(kept, Err(ExpanderError::Id(IdError::Uri { .. }))), "{kept:?}");
        assert_eq!(lost, NO_LOSS);
    }

    #[test]
    fn a_link_with_an_absent_identifier_fails_the_entity_being_built_without_a_lost_link() {
        let Kept { kept, lost } = keep(Err(IdError::Absent {
            entity_type: name("Owner").into(),
            label: EntityLabel::new("owner").unwrap(),
            namespaces: TemplateNamespaces::V4,
        }));

        assert!(matches!(kept, Err(ExpanderError::Id(IdError::Absent { .. }))), "{kept:?}");
        assert_eq!(lost, NO_LOSS);
    }
}
