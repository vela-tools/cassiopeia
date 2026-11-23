use crate::{
    error::ExpanderError,
    expander::Expander,
    expansion::Expansion,
    expansion_losses::ExpansionLosses,
    expiry_resolver::ExpiryResolver,
    router::MappingRouter,
    urn::generator::UrnGenerator,
};
use cassiopeia_common::parallelism::Parallelism;
use cassiopeia_ir::{
    fragment::Fragment,
    instance_index::InstanceIndex,
    mapped::Mapped,
    parent_context::{ParentContext, ParentContextType},
    record::Record,
    relationship_key::RelationshipKey,
    relationship_path::RelationshipPath,
    source_position::SourcePosition,
};
use cassiopeia_mapping::{
    attribute::Attribute,
    mapping::Mapping,
    template::{resolver::TemplateResolver, run_variables::RunVariables, template_input::TemplateInput},
};
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, name::NameBuf, scope::NgsiLdScope};
use chrono::{DateTime, Utc};
use rayon::prelude::*;
use serde_json::Value;
use std::sync::Arc;
use urn_rs::Urn;

mod synthetic_entities;

/// What one entity of a record is written under: its id, and the scope and `expiresAt` the record
/// resolves for it. An entity without all three is not written.
struct EntityHead {
    /// The entity's id.
    urn: Urn,
    /// The entity's scope, or `None` when no scope resolves for the record.
    scope: Option<NgsiLdScope>,
    /// The entity's `expiresAt`, or `None` when the record declares none or it reads as no instant.
    expires_at: Option<DateTime<Utc>>,
}

/// Expands records into fragments, routing each to the mapping its source collection selects.
///
/// A `GenericExpander` is immutable after construction and holds its mappings behind `Arc`s via a
/// [`MappingRouter`], so it can be shared across the rayon workers that expand a batch. It expects
/// every mapping's templates to have already been compiled (see
/// [`ExpanderCompiler`](crate::compiler::ExpanderCompiler)) and the resolver to have been taken from
/// the runner afterwards. The single shared [`UrnGenerator`] serves every mapping, since the mapping
/// is passed per call rather than bound into the generator.
pub struct GenericExpander {
    router: MappingRouter,
    urn_generator: UrnGenerator,
    expiry_resolver: ExpiryResolver,
    parallelism: Parallelism,
    /// The run variables this lane's records are read with, which a mapping reads as
    /// `{{ vars.<name> }}`. They travel beside each record on its fragments rather than inside it, so
    /// the record stays what the source gave.
    variables: RunVariables,
}

impl GenericExpander {
    /// Creates an expander for an already-compiled set of mappings and the resolver that backs them.
    ///
    /// `variables` is this lane's effective run variables (the manifest's global `vars` overlaid by
    /// CLI `--var` and this input's own `vars`), carried on every fragment the lane produces.
    #[must_use]
    pub fn new(router: MappingRouter, resolver: TemplateResolver, variables: RunVariables) -> GenericExpander {
        GenericExpander {
            router,
            // Cloning the resolver shares its engine through an `Arc`, so both hold the same one.
            expiry_resolver: ExpiryResolver::new(resolver.clone()),
            urn_generator: UrnGenerator::new(resolver),
            parallelism: Parallelism::Parallel,
            variables,
        }
    }

    /// Builds the fragment of one entity of this lane, carrying the lane's run variables beside its
    /// source data and the place of the entity in the source.
    fn fragment(&self, source_data: Value, head: EntityHead, position: SourcePosition, parent_context: Option<Vec<ParentContext>>) -> Fragment {
        Fragment::builder()
            .source_data(source_data)
            .target_urn(head.urn)
            .position(position)
            .scope(head.scope)
            .expires_at(head.expires_at)
            .parent_context(parent_context)
            // Every fragment of the lane shares one map, so the clone only bumps its reference count.
            .variables(self.variables.clone())
            .build()
    }

    /// Sets whether batch expansion runs across threads.
    #[must_use]
    pub const fn with_parallelism(mut self, parallelism: Parallelism) -> GenericExpander {
        self.parallelism = parallelism;
        self
    }

    /// Expands one record's data into the entities it describes under the mapping the router
    /// selected for it: each synthetic entity its attributes declare, in their order, then the main
    /// entity.
    ///
    /// Each entity stands on its own. One whose identity, scope, or `expiresAt` fails comes back as
    /// that failure in its place, and the others are still written: none needs another to exist,
    /// and a run that meets the same entity in another record would write it anyway. Links follow
    /// existence, so the main entity links only to the synthetic entities that are written, and a
    /// synthetic entity is linked back only from a main entity that is. A relationship that names no
    /// target, because its source resolves to nothing or fails to render, is left out, and the
    /// entity is still written without it.
    fn expand_value(
        &self,
        mapping: &Arc<Mapping>,
        data: Value,
        position: SourcePosition,
        losses: &ExpansionLosses,
    ) -> Vec<Result<Mapped<Fragment>, ExpanderError>> {
        let input = TemplateInput::new(&data, &self.variables);
        let main = self
            .urn_generator
            .generate_id(mapping, input)
            .map_err(ExpanderError::from)
            .and_then(|urn| self.head(mapping, urn, input, losses))
            .and_then(|head| {
                let expansion = Expansion {
                    holder: Some(&head.urn),
                    input,
                    position,
                    losses,
                };
                let links = self.mint_links(mapping, &expansion)?;
                Ok((head, links))
            });

        let mut entities = Vec::new();
        let expansion = Expansion {
            holder: main.as_ref().ok().map(|(head, _)| &head.urn),
            input,
            position,
            losses,
        };
        let synthetic_links = self.expand_synthetic_entities(mapping, &expansion, &mut entities);

        let main = main.map(|(head, mut links)| {
            links.extend(synthetic_links);
            let parent_context = if links.is_empty() { None } else { Some(links) };
            let fragment = self.fragment(data, head, position.nth_fragment(entities.len()), parent_context);
            Mapped::new(fragment, Arc::clone(mapping))
        });
        entities.push(main);

        entities
    }

    /// What `mapping`'s entity, minted as `urn`, is written under for this record, or why it cannot
    /// be written: a scope or an `expiresAt` that fails to resolve.
    fn head(&self, mapping: &Mapping, urn: Urn, input: TemplateInput<'_>, losses: &ExpansionLosses) -> Result<EntityHead, ExpanderError> {
        let scope = self.urn_generator.generate_scope(mapping, input)?;
        let expires_at = self.expiry_resolver.resolve(mapping, &urn, input, &losses.expiries)?;
        Ok(EntityHead { urn, scope, expires_at })
    }

    /// Mints the objects of every relationship the main entity holds that materialises no synthetic
    /// entity, top-level and nested, each recorded under the key its object is stored by.
    fn mint_links(&self, mapping: &Mapping, expansion: &Expansion<'_>) -> Result<Vec<ParentContext>, ExpanderError> {
        let mut links = Vec::new();
        for (attribute_name, attribute) in mapping.attributes() {
            if attribute.synthetic_entity().is_none() && attribute.target().is_some() {
                self.mint_attribute_links(attribute_name, attribute, expansion, &mut links)?;
            }
        }

        // A mapping that declares a nested relationship mints its objects too, under a multi-segment
        // path (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2 with 4.5.3). The gate keeps this recursion off
        // the hot path entirely for the common mapping that declares none.
        if mapping.has_nested_relationships() {
            for (attribute_name, attribute) in mapping.attributes() {
                let path = RelationshipPath::flat(attribute_name.clone());
                self.mint_nested_relationships(attribute, &path, expansion, &mut links)?;
            }
        }

        Ok(links)
    }

    /// Mints the objects of the one top-level relationship `attribute` declares, which names its
    /// target entity type.
    fn mint_attribute_links(
        &self,
        attribute_name: &NameBuf,
        attribute: &Attribute,
        expansion: &Expansion<'_>,
        links: &mut Vec<ParentContext>,
    ) -> Result<(), ExpanderError> {
        let path = || RelationshipPath::flat(attribute_name.clone());
        let input = expansion.input;
        match (attribute.kind(), attribute.instances()) {
            (NgsiLdAttributeKind::ListRelationship, Some(instances)) => {
                // A list relationship carrying instances (ETSI GS CIM 009 v1.9.1 clause 4.5.5, EXAMPLE
                // 19) fans each instance's own source into child edges, each recorded under the
                // instance that minted it, so the instance boundaries reach the transformer intact
                // however many tokens an instance dropped.
                for (index, instance) in instances.iter().enumerate() {
                    let minted = self.urn_generator.generate_instance_child_ids(instance, attribute, input);
                    for child_urn in expansion.keep(minted, path)?.into_iter().flatten() {
                        links.push(ParentContext::new(
                            ParentContextType::Child(child_urn),
                            Self::instance_key(attribute_name, index),
                        ));
                    }
                }
            }
            (NgsiLdAttributeKind::ListRelationship, None) => {
                // A list relationship fans its source out into one object per identifier, so a field
                // holding several ids links to each of them.
                let minted = self.urn_generator.generate_child_ids(attribute, input);
                for child_urn in expansion.keep(minted, path)?.into_iter().flatten() {
                    links.push(ParentContext::new(ParentContextType::Child(child_urn), Self::top_level_key(attribute_name)));
                }
            }
            (NgsiLdAttributeKind::Relationship, Some(instances)) => {
                // A multi-attribute Relationship (clause 4.5.5) mints one object per instance,
                // recorded under that instance; an instance that names no target contributes no
                // link and so has no object under its index.
                for (index, instance) in instances.iter().enumerate() {
                    let minted = self.urn_generator.generate_instance_child_id(instance, attribute, input);
                    if let Some(child_urn) = expansion.keep(minted, path)? {
                        links.push(ParentContext::new(
                            ParentContextType::Child(child_urn),
                            Self::instance_key(attribute_name, index),
                        ));
                    }
                }
            }
            (NgsiLdAttributeKind::Relationship, None) => {
                if let Some(child_urn) = expansion.keep(self.urn_generator.generate_child_id(attribute, input), path)? {
                    links.push(ParentContext::new(ParentContextType::Child(child_urn), Self::top_level_key(attribute_name)));
                }
            }
            (
                NgsiLdAttributeKind::Property
                | NgsiLdAttributeKind::GeoProperty
                | NgsiLdAttributeKind::LanguageProperty
                | NgsiLdAttributeKind::VocabProperty
                | NgsiLdAttributeKind::ListProperty
                | NgsiLdAttributeKind::JsonProperty,
                _,
            ) => {}
        }

        Ok(())
    }

    /// Mints the objects of every relationship declared as a sub-attribute of `attribute`, recording
    /// each under its full [`RelationshipPath`] from the entity.
    ///
    /// The same minting primitives serve top-level and nested relationships, so a nested object is
    /// shaped identically to a top-level one; only the path differs (multi-segment here). A nested
    /// relationship that names no target in this record, because its source resolves to nothing or
    /// fails to render, mints nothing, dropped in lockstep with the extractor's per-path lookup,
    /// exactly as a top-level relationship is. The walk descends every sub-attribute, since a
    /// Property sub-attribute may itself carry a nested relationship, and a nested relationship a
    /// further one.
    fn mint_nested_relationships(
        &self,
        attribute: &Attribute,
        path: &RelationshipPath,
        expansion: &Expansion<'_>,
        child_contexts: &mut Vec<ParentContext>,
    ) -> Result<(), ExpanderError> {
        let Some(properties) = attribute.properties() else {
            return Ok(());
        };

        for (name, property) in properties {
            let child_path = path.push(name.clone());
            if property.target().is_some() {
                let minted = match property.kind() {
                    NgsiLdAttributeKind::Relationship => expansion
                        .keep(self.urn_generator.generate_child_id(property, expansion.input), || child_path.clone())?
                        .into_iter()
                        .collect(),
                    NgsiLdAttributeKind::ListRelationship => expansion
                        .keep(self.urn_generator.generate_child_ids(property, expansion.input), || child_path.clone())?
                        .unwrap_or_default(),
                    NgsiLdAttributeKind::Property
                    | NgsiLdAttributeKind::GeoProperty
                    | NgsiLdAttributeKind::LanguageProperty
                    | NgsiLdAttributeKind::VocabProperty
                    | NgsiLdAttributeKind::ListProperty
                    | NgsiLdAttributeKind::JsonProperty => Vec::new(),
                };
                for child_urn in minted {
                    child_contexts.push(ParentContext::new(
                        ParentContextType::Child(child_urn),
                        RelationshipKey::Path(child_path.clone()),
                    ));
                }
            }
            self.mint_nested_relationships(property, &child_path, expansion, child_contexts)?;
        }

        Ok(())
    }

    /// The key a top-level relationship records its objects under: its one-segment path.
    fn top_level_key(attribute_name: &NameBuf) -> RelationshipKey {
        RelationshipKey::Path(RelationshipPath::flat(attribute_name.clone()))
    }

    /// The key one instance of a multi-attribute relationship records its objects under: the
    /// attribute and the instance's declaration index (ETSI GS CIM 009 v1.9.1 clause 4.5.5).
    fn instance_key(attribute_name: &NameBuf, index: usize) -> RelationshipKey {
        RelationshipKey::Instance {
            attribute: attribute_name.clone(),
            index: InstanceIndex::from(index),
        }
    }
}

impl Expander for GenericExpander {
    fn expand(&self, record: Record, position: SourcePosition, losses: &ExpansionLosses) -> Vec<Result<Mapped<Fragment>, ExpanderError>> {
        match self.router.select(record.collection().as_ref()) {
            Ok(mapping) => self.expand_value(mapping, Value::Object(record.into_data()), position, losses),
            Err(unrouted) => vec![Err(unrouted)],
        }
    }

    fn expand_batch(&self, records: Vec<Record>, first: SourcePosition, losses: &ExpansionLosses) -> Vec<Result<Mapped<Fragment>, ExpanderError>> {
        let expand = |(offset, record)| self.expand(record, first.advanced(offset), losses);
        match self.parallelism {
            Parallelism::Parallel => records.into_par_iter().enumerate().flat_map_iter(expand).collect(),
            Parallelism::Sequential => records.into_iter().enumerate().flat_map(expand).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        compiler::ExpanderCompiler,
        error::ExpanderError,
        expander::Expander,
        expansion_losses::ExpansionLosses,
        generic::GenericExpander,
        router::{CollectionRoutes, MappingRouter},
        urn::{error::UrnError, scope_error::ScopeError},
    };
    use cassiopeia_batch_sink::batch_sink::BatchSink;
    use cassiopeia_common::collection::CollectionName;
    use cassiopeia_ir::{fragment::Fragment, mapped::Mapped, parent_context::ParentContextType, record::Record, source_position::SourcePosition};
    use cassiopeia_mapping::{
        mapping::Mapping,
        template::{run_variables::RunVariables, runner::TemplateRunner},
    };
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};
    use std::{error::Error, path::Path, sync::Arc};

    fn compiled(document: &str, runner: &mut TemplateRunner) -> Arc<Mapping> {
        let mut mapping = Mapping::from_json5(document, Path::new("test.json5"), runner).unwrap();
        ExpanderCompiler::compile(&mut mapping, Path::new("test.json5"), runner).unwrap();
        Arc::new(mapping)
    }

    /// An expander bundled with the fresh loss sinks its expansions record into, so a test that cares
    /// about a sink can read it and every other test passes them through untouched.
    struct ExpanderUnderTest {
        expander: GenericExpander,
        losses: ExpansionLosses,
    }

    /// What a record expanded into: the fragments of the entities that are written, and the failures
    /// of those that are not, each in the order the record describes them.
    struct Expanded {
        written: Vec<Mapped<Fragment>>,
        failed: Vec<ExpanderError>,
    }

    impl Expanded {
        /// The id of every entity that is written.
        fn urns(&self) -> Vec<String> {
            self.written.iter().map(urn).collect()
        }

        /// The fragment of the written entity `target`.
        fn entity(&self, target: &str) -> &Mapped<Fragment> {
            self.written.iter().find(|fragment| urn(fragment) == target).expect("the entity is written")
        }
    }

    impl ExpanderUnderTest {
        /// Expands `record` into its fragments, or into the first failure that keeps one of its
        /// entities from being written.
        fn expand(&self, record: Record) -> Result<Vec<Mapped<Fragment>>, ExpanderError> {
            Expander::expand(&self.expander, record, SourcePosition::first_of(0), &self.losses)
                .into_iter()
                .collect()
        }

        /// Expands `record`, keeping apart the entities that are written and those that are not.
        fn expand_entities(&self, record: Record) -> Expanded {
            let mut entities = Expanded {
                written: Vec::new(),
                failed: Vec::new(),
            };
            for entity in Expander::expand(&self.expander, record, SourcePosition::first_of(0), &self.losses) {
                match entity {
                    Ok(fragment) => entities.written.push(fragment),
                    Err(error) => entities.failed.push(error),
                }
            }
            entities
        }

        /// Every relationship whose template failed, as its dotted path, the first entity that lost
        /// it, and how many entities did.
        fn lost_links(self) -> Vec<(String, String, u64)> {
            BatchSink::from(self.losses.links)
                .into_entries()
                .map(|(path, lost)| (path.declaration.to_string(), lost.entity.to_string(), lost.occurrences.get()))
                .collect()
        }
    }

    fn expander(document: &str) -> ExpanderUnderTest {
        expander_with_vars(document, Map::new())
    }

    fn expander_with_vars(document: &str, vars: Map<String, Value>) -> ExpanderUnderTest {
        let mut runner = TemplateRunner::new();
        let mapping = compiled(document, &mut runner);
        let resolver = runner.resolver();

        ExpanderUnderTest {
            expander: GenericExpander::new(MappingRouter::Single(mapping), resolver, RunVariables::new(vars)),
            losses: ExpansionLosses::new(),
        }
    }

    fn record(data: Value) -> Record {
        record_in(None, data)
    }

    fn record_in(collection: Option<CollectionName>, data: Value) -> Record {
        let Value::Object(map) = data else {
            panic!("test record must be a JSON object");
        };
        Record::new(collection, map)
    }

    fn urn(fragment: &Mapped<Fragment>) -> String {
        fragment.inner().target_urn().to_string()
    }

    #[test]
    fn a_dynamic_identity_produces_a_single_fragment_with_the_resolved_urn() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "Station-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "temperature": 21.5}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:AirQualityObserved:Station-1");
    }

    #[test]
    fn a_composite_identity_over_a_missing_null_or_empty_field_fails_the_entity_as_an_empty_identifier() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "Station-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        for data in [
            json!({"temperature": 21.5}),
            json!({"id": null, "temperature": 21.5}),
            json!({"id": "", "temperature": 21.5}),
        ] {
            let error = expander.expand(record(data)).unwrap_err();

            assert!(matches!(error, ExpanderError::Urn(UrnError::GeneratedIdEmpty { .. })), "{error:?}");
        }
    }

    #[test]
    fn a_run_variable_resolves_in_the_identity() {
        let mut vars = Map::new();
        vars.insert("region".to_string(), json!("Ljubljana"));
        let expander = expander_with_vars(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "{{ vars.region }}-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
            vars,
        );

        let fragments = expander.expand(record(json!({"id": 1, "temperature": 21.5}))).unwrap();

        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:Sensor:Ljubljana-1");
    }

    #[test]
    fn a_fragment_keeps_the_source_record_as_given_and_carries_the_lane_variables_beside_it() {
        let mut vars = Map::new();
        vars.insert("region".to_string(), json!("Ljubljana"));
        let expander = expander_with_vars(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "{{ vars.region }}-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
            vars,
        );
        let source = json!({"id": 1, "temperature": 21.5, "vars": "a source field"});

        // The record is consumed by the expansion, while the test keeps the source to compare with.
        let fragments = expander.expand(record(source.clone())).unwrap();

        assert_eq!(fragments[0].inner().source_data(), &source);
        assert_eq!(fragments[0].inner().variables().as_value(), &json!({"region": "Ljubljana"}));
    }

    #[test]
    fn a_run_variable_is_absent_when_the_lane_declares_none() {
        // A lane that sets no variables reads `{{ vars.region }}` as a missing variable, so the
        // composite identity names no entity, exactly as any other absent field would.
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "S{{ vars.region }}-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let error = expander.expand(record(json!({"id": 1, "temperature": 21.5}))).unwrap_err();

        assert!(matches!(error, ExpanderError::Urn(UrnError::GeneratedIdEmpty { .. })), "{error:?}");
    }

    #[test]
    fn a_run_variable_reaches_a_per_token_synthetic_entity() {
        let mut vars = Map::new();
        vars.insert("suffix".to_string(), json!("X"));
        let expander = expander_with_vars(
            r#"{
                version: "v4",
                dataModel: "Mountain",
                identity: { entityName: "M-{{ id }}" },
                attributes: {
                    hasCountry: {
                        type: "ListRelationship",
                        source: "{{ countries }}",
                        target: { entity: "Country" },
                        syntheticEntity: {
                            dataModel: "Country",
                            identity: { entityName: "{{ this[0] }}-{{ vars.suffix }}" },
                            attributes: { name: { source: "{{ this[0] }}" } },
                        },
                    },
                },
            }"#,
            vars,
        );

        let fragments = expander.expand(record(json!({"id": 1, "countries": "Nepal, China"}))).unwrap();
        let urns: Vec<String> = fragments.iter().map(urn).collect();

        assert!(urns.contains(&"urn:ngsi-ld:Country:Nepal-X".to_string()));
        assert!(urns.contains(&"urn:ngsi-ld:Country:China-X".to_string()));
    }

    #[test]
    fn a_mapping_scope_becomes_the_fragment_scope() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "S-{{ id }}" },
                scope: "/Ljubljana",
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "temperature": 21.5}))).unwrap();
        let scope = fragments[0].inner().scope().as_ref().unwrap();

        assert_eq!(serde_json::to_value(scope).unwrap(), json!("/Ljubljana"));
    }

    #[test]
    fn a_list_of_mapping_scopes_resolves_per_record_into_the_fragment_scope() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "S-{{ id }}" },
                scope: ["/{{ country }}", "/{{ country }}/{{ city }}"],
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander
            .expand(record(json!({"id": 1, "country": "Slovenia", "city": "Ljubljana", "temperature": 21.5})))
            .unwrap();
        let scope = fragments[0].inner().scope().as_ref().unwrap();

        assert_eq!(serde_json::to_value(scope).unwrap(), json!(["/Slovenia", "/Slovenia/Ljubljana"]));
    }

    #[test]
    fn scope_templates_resolving_to_the_same_scope_yield_it_once() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "S-{{ id }}" },
                scope: ["/{{ city }}", "/{{ town }}"],
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander
            .expand(record(json!({"id": 1, "city": "Ljubljana", "town": "Ljubljana", "temperature": 21.5})))
            .unwrap();
        let scope = fragments[0].inner().scope().as_ref().unwrap();

        assert_eq!(serde_json::to_value(scope).unwrap(), json!("/Ljubljana"));
    }

    #[test]
    fn a_scope_template_with_a_missing_field_contributes_no_scope() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "S-{{ id }}" },
                scope: ["/{{ country }}", "/{{ country }}/{{ city }}"],
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "country": "Slovenia", "temperature": 21.5}))).unwrap();
        let scope = fragments[0].inner().scope().as_ref().unwrap();

        assert_eq!(serde_json::to_value(scope).unwrap(), json!("/Slovenia"));
    }

    #[test]
    fn a_single_scope_template_over_a_missing_field_leaves_the_fragment_unscoped() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "S-{{ id }}" },
                scope: "/{{ city }}",
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "temperature": 21.5}))).unwrap();

        assert_eq!(fragments[0].inner().scope(), &None);
    }

    #[test]
    fn a_mapping_without_a_scope_produces_an_unscoped_fragment() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "S-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "temperature": 21.5}))).unwrap();

        assert_eq!(fragments[0].inner().scope(), &None);
    }

    #[test]
    fn a_synthetic_entity_takes_its_own_scope_not_its_parents() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Building",
                identity: { entityName: "B-{{ id }}" },
                scope: "/Buildings",
                attributes: {
                    owner: {
                        type: "Relationship",
                        source: "{{ owner_id }}",
                        target: { entity: "Organization" },
                        syntheticEntity: {
                            dataModel: "Organization",
                            identity: { entityName: "{{ owner_id }}" },
                            scope: "/Organizations/{{ region }}",
                            attributes: { name: { source: "{{ owner_name }}" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander
            .expand(record(json!({"id": 1, "owner_id": "acme", "owner_name": "ACME", "region": "Coast"})))
            .unwrap();
        let scope_of = |target: &str| {
            let fragment = fragments.iter().find(|fragment| urn(fragment) == target).unwrap();
            serde_json::to_value(fragment.inner().scope().as_ref().unwrap()).unwrap()
        };

        assert_eq!(scope_of("urn:ngsi-ld:Building:B-1"), json!("/Buildings"));
        assert_eq!(scope_of("urn:ngsi-ld:Organization:acme"), json!("/Organizations/Coast"));
    }

    #[test]
    fn an_expires_at_resolves_per_record_from_a_record_field() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "S-{{ id }}" },
                expiresAt: "{{ until }}",
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander
            .expand(record(json!({"id": 1, "temperature": 21.5, "until": "2026-10-25T13:00:00Z"})))
            .unwrap();

        assert_eq!(fragments[0].inner().expires_at(), &Some(Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap()));
    }

    #[test]
    fn a_numeric_expires_at_reads_as_an_epoch() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "S-{{ id }}" },
                expiresAt: "{{ until }}",
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "until": 1_775_253_620}))).unwrap();

        assert_eq!(fragments[0].inner().expires_at(), &Utc.timestamp_opt(1_775_253_620, 0).single());
    }

    #[test]
    fn an_expires_at_template_over_a_missing_field_leaves_the_fragment_without_one() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "S-{{ id }}" },
                expiresAt: "{{ until }}",
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "temperature": 21.5}))).unwrap();

        assert_eq!(fragments[0].inner().expires_at(), &None);
        assert!(expander.losses.expiries.is_empty());
    }

    #[test]
    fn an_unreadable_expires_at_drops_the_expiry_keeps_the_record_and_names_the_entity() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "S-{{ id }}" },
                expiresAt: "{{ until }}",
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander
            .expand(record(json!({"id": 1, "temperature": 21.5, "until": "the day after tomorrow"})))
            .unwrap();

        assert_eq!(fragments[0].inner().expires_at(), &None);
        assert_eq!(fragments[0].inner().target_urn().to_string(), "urn:ngsi-ld:AirQualityObserved:S-1");
        let entries = BatchSink::from(expander.losses.expiries).into_entries().collect::<Vec<_>>();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0.as_str(), "AirQualityObserved");
        assert_eq!(entries[0].1.exemplar.to_string(), "urn:ngsi-ld:AirQualityObserved:S-1");
        assert_eq!(entries[0].1.unreadable.example.as_ref(), "the day after tomorrow");
        assert_eq!(entries[0].1.unreadable.occurrences.get(), 1);
    }

    #[test]
    fn an_expires_at_template_that_fails_to_render_keeps_the_entity_from_being_written_as_an_expiry_failure() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "S-{{ id }}" },
                expiresAt: "{{ until + 1 }}",
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let result = expander.expand(record(json!({"id": 1})));

        assert!(matches!(result, Err(ExpanderError::Expiry(_))), "{result:?}");
        assert!(expander.losses.expiries.is_empty());
    }

    #[test]
    fn a_blank_expires_at_is_an_absent_member_rather_than_an_unreadable_one() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "S-{{ id }}" },
                expiresAt: "{{ until }}",
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "until": "   "}))).unwrap();

        assert_eq!(fragments[0].inner().expires_at(), &None);
        assert!(expander.losses.expiries.is_empty());
    }

    #[test]
    fn a_mapping_without_an_expires_at_produces_a_fragment_without_one() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "S-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "temperature": 21.5}))).unwrap();

        assert_eq!(fragments[0].inner().expires_at(), &None);
    }

    #[test]
    fn a_synthetic_entity_takes_its_own_expiry_not_its_parents() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Building",
                identity: { entityName: "B-{{ id }}" },
                expiresAt: "{{ building_until }}",
                attributes: {
                    owner: {
                        type: "Relationship",
                        source: "{{ owner_id }}",
                        target: { entity: "Organization" },
                        syntheticEntity: {
                            dataModel: "Organization",
                            identity: { entityName: "{{ owner_id }}" },
                            expiresAt: "{{ org_until }}",
                            attributes: { name: { source: "{{ owner_name }}" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander
            .expand(record(json!(
                {"id": 1, "owner_id": "acme", "owner_name": "ACME", "building_until": "2026-01-01T00:00:00Z", "org_until": "2027-01-01T00:00:00Z"}
            )))
            .unwrap();
        let expires_at_of = |target: &str| {
            let fragment = fragments.iter().find(|fragment| urn(fragment) == target).unwrap();
            fragment.inner().expires_at()
        };

        assert_eq!(
            expires_at_of("urn:ngsi-ld:Building:B-1"),
            &Some(Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap())
        );
        assert_eq!(
            expires_at_of("urn:ngsi-ld:Organization:acme"),
            &Some(Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap())
        );
    }

    #[test]
    fn a_relationship_attribute_attaches_a_child_context_to_the_main_fragment() {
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
        let contexts = fragments[0].inner().parent_context().as_ref().unwrap();
        assert_eq!(contexts.len(), 1);
        assert_eq!(contexts[0].key().to_string(), "refRoad");
        match contexts[0].urn() {
            ParentContextType::Child(child) => assert_eq!(child.to_string(), "urn:ngsi-ld:Road:99"),
            ParentContextType::Parent(_) => panic!("relationship must produce a child context"),
        }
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
        assert_eq!(fragments[0].inner().parent_context(), &None);
    }

    #[test]
    fn a_relationship_whose_list_form_source_has_an_absent_field_part_mints_no_link_and_keeps_the_entity() {
        let expander = road_expander(r#"["Road-", "{{ road_id }}"]"#);

        let fragments = expander.expand(record(json!({"id": 1, "road_id": null}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:AirQualityObserved:Station-1");
        assert_eq!(fragments[0].inner().parent_context(), &None);
    }

    #[test]
    fn a_relationship_whose_list_form_source_has_every_field_part_present_links_the_joined_target() {
        let expander = road_expander(r#"["Road-", "{{ road_id }}"]"#);

        let fragments = expander.expand(record(json!({"id": 1, "road_id": 99}))).unwrap();

        assert_eq!(child_urns(&fragments[0]), ["urn:ngsi-ld:Road:Road-99"]);
    }

    #[test]
    fn a_synthetic_entity_produces_a_second_fragment_linked_to_the_main_one() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "Station-{{ id }}" },
                attributes: {
                    device: {
                        type: "Relationship",
                        syntheticEntity: {
                            version: "v4",
                            dataModel: "Device",
                            identity: { entityName: "Dev-{{ id }}" },
                            attributes: { name: { source: "{{ name }}" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "name": "sensor"}))).unwrap();

        assert_eq!(fragments.len(), 2);
        let urns: Vec<String> = fragments.iter().map(urn).collect();
        assert!(urns.contains(&"urn:ngsi-ld:Device:Dev-1".to_string()));
        assert!(urns.contains(&"urn:ngsi-ld:AirQualityObserved:Station-1".to_string()));

        let device = fragments.iter().find(|fragment| urn(fragment).contains("Device")).unwrap();
        let parent = device.inner().parent_context().as_ref().unwrap();
        match parent[0].urn() {
            ParentContextType::Parent(main) => assert_eq!(main.to_string(), "urn:ngsi-ld:AirQualityObserved:Station-1"),
            ParentContextType::Child(_) => panic!("synthetic entity must link back to its parent"),
        }
    }

    #[test]
    fn a_batch_places_every_fragment_after_its_record_s_earlier_fragments_and_records() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "Station-{{ id }}" },
                attributes: {
                    device: {
                        type: "Relationship",
                        syntheticEntity: {
                            version: "v4",
                            dataModel: "Device",
                            identity: { entityName: "Dev-{{ id }}" },
                            attributes: { name: { source: "{{ name }}" } },
                        },
                    },
                },
            }"#,
        );
        let first = SourcePosition::first_of(2).advanced(10);
        let records = (1..=3).map(|id| record(json!({"id": id, "name": "sensor"}))).collect();

        let positions: Vec<SourcePosition> = expander
            .expander
            .expand_batch(records, first, &expander.losses)
            .into_iter()
            .map(|fragment| *fragment.unwrap().inner().position())
            .collect();

        let fragments_of = |record: SourcePosition| [record.nth_fragment(0), record.nth_fragment(1)];
        assert_eq!(
            positions,
            [fragments_of(first), fragments_of(first.advanced(1)), fragments_of(first.advanced(2))].concat()
        );
    }

    #[test]
    fn a_list_relationship_with_a_synthetic_entity_materialises_one_target_per_token() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Mountain",
                identity: { entityName: "M-{{ id }}" },
                attributes: {
                    hasCountry: {
                        type: "ListRelationship",
                        source: "{{ countries }}",
                        target: { entity: "Country" },
                        syntheticEntity: {
                            dataModel: "Country",
                            identity: { entityName: "{{ this[0] }}" },
                            attributes: { name: { source: "{{ this[0] }}" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "countries": "Nepal, China"}))).unwrap();

        // The main Mountain plus one materialised Country per token.
        assert_eq!(fragments.len(), 3);
        let urns: Vec<String> = fragments.iter().map(urn).collect();
        assert!(urns.contains(&"urn:ngsi-ld:Country:Nepal".to_string()));
        assert!(urns.contains(&"urn:ngsi-ld:Country:China".to_string()));
        assert!(urns.contains(&"urn:ngsi-ld:Mountain:M-1".to_string()));

        // The main entity links to both countries through the one list relationship.
        let mountain = fragments.iter().find(|fragment| urn(fragment).contains("Mountain")).unwrap();
        let contexts = mountain.inner().parent_context().as_ref().unwrap();
        assert_eq!(contexts.len(), 2);
        for context in contexts {
            match context.urn() {
                ParentContextType::Child(child) => assert!(child.to_string().starts_with("urn:ngsi-ld:Country:")),
                ParentContextType::Parent(_) => panic!("list relationship must produce child contexts"),
            }
        }

        // A materialised target is emitted as an entity in its own right, not linked back as a child.
        let country = fragments.iter().find(|fragment| urn(fragment).contains("Country")).unwrap();
        assert_eq!(country.inner().parent_context(), &None);
    }

    /// An `AircraftModel` mapping over a headerless `planes.dat` record whose single
    /// `belongsToAircraftType` Relationship materialises its target as a synthetic `AircraftType`
    /// named by `synthetic_identity`.
    fn aircraft_expander(synthetic_identity: &str) -> ExpanderUnderTest {
        let document = r#"{
            version: "v4",
            dataModel: "AircraftModel",
            identity: { entityName: "{{ this[2] }}" },
            attributes: {
                belongsToAircraftType: {
                    source: "{% if this[1] %}{{ this[1] }}{% endif %}",
                    type: "Relationship",
                    target: { entity: "AircraftType" },
                    syntheticEntity: {
                        dataModel: "AircraftType",
                        identity: { entityName: "SYNTHETIC_IDENTITY" },
                        attributes: { codeIATA: { source: "{{ this[1] }}", type: "Property", transformation: "string" } },
                    },
                },
            },
        }"#;
        expander(&document.replace("SYNTHETIC_IDENTITY", synthetic_identity))
    }

    /// Asserts that a record whose aircraft-type code is absent yields only the main `BE58` fragment,
    /// with no synthetic fragment and no relationship context.
    fn assert_only_the_main_aircraft_model(fragments: &[Mapped<Fragment>]) {
        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:AircraftModel:BE58");
        assert_eq!(fragments[0].inner().parent_context(), &None);
    }

    #[test]
    fn a_synthetic_relationship_whose_identity_reads_a_null_field_emits_no_target_and_no_link() {
        let expander = aircraft_expander("{{ this[1] }}");

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": null, "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
    }

    #[test]
    fn a_synthetic_relationship_whose_guarded_identity_renders_empty_emits_no_target_and_no_link() {
        let expander = aircraft_expander("{% if this[1] %}{{ this[1] }}{% endif %}");

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": null, "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
    }

    #[test]
    fn a_synthetic_relationship_whose_identity_reads_empty_text_emits_no_target_and_no_link() {
        let expander = aircraft_expander("{{ this[1] }}");

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": "", "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
    }

    #[test]
    fn a_synthetic_relationship_whose_composite_identity_reads_a_missing_field_emits_no_target_and_no_link() {
        // The relationship source `this[1]` is present, so only the synthetic identity's absent
        // `this[3]` can tell that this record names no aircraft type.
        let expander = aircraft_expander("Type-{{ this[3] }}");

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": "E7W", "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
    }

    #[test]
    fn a_synthetic_relationship_whose_source_is_empty_emits_no_target_even_when_its_identity_resolves() {
        // The identity's static prefix keeps it non-empty, so only the relationship source, which the
        // guard renders empty, can tell that this record names no aircraft type.
        let expander = aircraft_expander("Type-{{ this[2] }}");

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": null, "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
    }

    #[test]
    fn a_synthetic_relationship_with_a_present_code_emits_its_target_linked_to_the_main_entity() {
        let expander = aircraft_expander("{{ this[1] }}");

        let fragments = expander
            .expand(record(json!({"0": "Embraer 175 (long wing)", "1": "E7W", "2": "E75L"})))
            .unwrap();

        assert_eq!(fragments.len(), 2);
        let main = fragments.iter().find(|fragment| urn(fragment) == "urn:ngsi-ld:AircraftModel:E75L").unwrap();
        let aircraft_type = fragments.iter().find(|fragment| urn(fragment) == "urn:ngsi-ld:AircraftType:E7W").unwrap();

        // A single synthetic Relationship records its one edge on the synthetic fragment, pointing back
        // at the main entity, rather than as a child context on the main fragment.
        assert_eq!(main.inner().parent_context(), &None);
        let contexts = aircraft_type.inner().parent_context().as_ref().unwrap();
        assert_eq!(contexts.len(), 1);
        assert_eq!(contexts[0].key().to_string(), "belongsToAircraftType");
        match contexts[0].urn() {
            ParentContextType::Parent(parent) => assert_eq!(parent.to_string(), "urn:ngsi-ld:AircraftModel:E75L"),
            ParentContextType::Child(_) => panic!("a synthetic entity must link back to its parent"),
        }
    }

    #[test]
    fn a_synthetic_relationship_whose_identity_fails_to_render_emits_no_target_and_no_link_and_records_the_failure() {
        let expander = aircraft_expander("{{ missing | split(pat=' ') }}");

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": "E7W", "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
        assert_eq!(
            expander.lost_links(),
            [("belongsToAircraftType".to_string(), "urn:ngsi-ld:AircraftModel:BE58".to_string(), 1)]
        );
    }

    #[test]
    fn a_synthetic_relationship_whose_source_fails_to_render_emits_no_target_and_no_link_and_records_the_failure() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AircraftModel",
                identity: { entityName: "{{ this[2] }}" },
                attributes: {
                    belongsToAircraftType: {
                        source: "{{ this[1] | lower }}",
                        type: "Relationship",
                        target: { entity: "AircraftType" },
                        syntheticEntity: {
                            dataModel: "AircraftType",
                            identity: { entityName: "Type-{{ this[2] }}" },
                            attributes: { codeIATA: { source: "{{ this[1] }}", type: "Property", transformation: "string" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"0": "Beechcraft Baron", "1": null, "2": "BE58"}))).unwrap();

        assert_only_the_main_aircraft_model(&fragments);
        assert_eq!(
            expander.lost_links(),
            [("belongsToAircraftType".to_string(), "urn:ngsi-ld:AircraftModel:BE58".to_string(), 1)]
        );
    }

    /// A `Station` mapping whose `owner` Relationship materialises a synthetic `Organization`, the
    /// station named by `station_name` and declaring `station_head` beside its identity, the
    /// organization declaring `owner_head` beside its own.
    fn station_expander(station_name: &str, station_head: &str, owner_head: &str) -> ExpanderUnderTest {
        let document = r#"{
            version: "v4",
            dataModel: "Station",
            identity: { entityName: "STATION_NAME" },
            STATION_HEAD
            attributes: {
                name: { source: "{{ name }}" },
                owner: {
                    type: "Relationship",
                    syntheticEntity: {
                        dataModel: "Organization",
                        identity: { entityName: "{{ owner_id }}" },
                        OWNER_HEAD
                        attributes: { name: { source: "{{ owner_name }}" } },
                    },
                },
            },
        }"#;
        expander(
            &document
                .replace("STATION_NAME", station_name)
                .replace("STATION_HEAD", station_head)
                .replace("OWNER_HEAD", owner_head),
        )
    }

    /// A station record owned by `O2`, carrying `fields` beside the owner's.
    fn owned_station(fields: Value) -> Record {
        let Value::Object(fields) = fields else {
            panic!("the station fields must be a JSON object");
        };
        let mut data: Map<String, Value> = [("owner_id", "O2"), ("owner_name", "ÖBB"), ("owner_zone", "Wien")]
            .into_iter()
            .map(|(field, value)| (field.to_owned(), json!(value)))
            .collect();
        data.extend(fields);
        record(Value::Object(data))
    }

    /// Asserts that `entities` wrote `Organization:O2` alone, linked to no station, and that the
    /// station's one failure is the one `is_station_failure` accepts.
    fn assert_only_the_unlinked_owner_is_written(entities: &Expanded, is_station_failure: impl Fn(&ExpanderError) -> bool) {
        assert_eq!(entities.urns(), ["urn:ngsi-ld:Organization:O2"]);
        assert_eq!(entities.entity("urn:ngsi-ld:Organization:O2").inner().parent_context(), &None);
        assert!(
            matches!(entities.failed.as_slice(), [failure] if is_station_failure(failure)),
            "{:?}",
            entities.failed
        );
    }

    #[test]
    fn a_main_identity_that_resolves_to_nothing_leaves_out_the_main_entity_and_writes_the_synthetic_one_unlinked() {
        let expander = station_expander("{{ station }}", "", "");

        let entities = expander.expand_entities(owned_station(json!({"name": "Unnamed"})));

        assert_only_the_unlinked_owner_is_written(&entities, |failure| matches!(failure, ExpanderError::Urn(UrnError::GeneratedIdEmpty { .. })));
        assert_eq!(expander.lost_links(), []);
    }

    #[test]
    fn a_main_identity_that_fails_to_render_leaves_out_the_main_entity_and_writes_the_synthetic_one_unlinked() {
        let expander = station_expander("{{ station | upper }}", "", "");

        let entities = expander.expand_entities(owned_station(json!({"name": "Unnamed"})));

        assert_only_the_unlinked_owner_is_written(&entities, |failure| matches!(failure, ExpanderError::Urn(UrnError::Template(_))));
        assert_eq!(expander.lost_links(), []);
    }

    #[test]
    fn an_illegal_main_scope_leaves_out_the_main_entity_and_writes_the_synthetic_one_unlinked() {
        let expander = station_expander("{{ station }}", r#"scope: "/{{ zone }}","#, "");

        let entities = expander.expand_entities(owned_station(json!({"station": "S3", "zone": "Graz Mitte"})));

        assert_only_the_unlinked_owner_is_written(&entities, |failure| matches!(failure, ExpanderError::Scope(ScopeError::Invalid { .. })));
    }

    #[test]
    fn a_main_scope_that_fails_to_render_leaves_out_the_main_entity_and_writes_the_synthetic_one_unlinked() {
        let expander = station_expander("{{ station }}", r#"scope: "{{ zone | upper }}","#, "");

        let entities = expander.expand_entities(owned_station(json!({"station": "S3"})));

        assert_only_the_unlinked_owner_is_written(&entities, |failure| matches!(failure, ExpanderError::Scope(ScopeError::Template(_))));
    }

    #[test]
    fn a_main_expires_at_that_fails_to_render_leaves_out_the_main_entity_and_writes_the_synthetic_one_unlinked() {
        let expander = station_expander("{{ station }}", r#"expiresAt: "{{ until + 1 }}","#, "");

        let entities = expander.expand_entities(owned_station(json!({"station": "S3"})));

        assert_only_the_unlinked_owner_is_written(&entities, |failure| matches!(failure, ExpanderError::Expiry(_)));
    }

    /// Asserts that `entities` wrote `Station:S3` alone, holding no link, and that the owner's one
    /// failure is the one `is_owner_failure` accepts.
    fn assert_only_the_unlinked_station_is_written(entities: &Expanded, is_owner_failure: impl Fn(&ExpanderError) -> bool) {
        assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S3"]);
        assert_eq!(entities.entity("urn:ngsi-ld:Station:S3").inner().parent_context(), &None);
        assert!(
            matches!(entities.failed.as_slice(), [failure] if is_owner_failure(failure)),
            "{:?}",
            entities.failed
        );
    }

    #[test]
    fn an_illegal_synthetic_scope_leaves_out_the_synthetic_entity_and_its_link_and_writes_the_main_one() {
        let expander = station_expander("{{ station }}", "", r#"scope: "/{{ owner_zone }}","#);

        let entities = expander.expand_entities(owned_station(json!({"station": "S3", "owner_zone": "Graz Mitte"})));

        assert_only_the_unlinked_station_is_written(&entities, |failure| matches!(failure, ExpanderError::Scope(ScopeError::Invalid { .. })));
    }

    #[test]
    fn a_synthetic_scope_that_fails_to_render_leaves_out_the_synthetic_entity_and_its_link_and_writes_the_main_one() {
        let expander = station_expander("{{ station }}", "", r#"scope: "{{ owner_region | upper }}","#);

        let entities = expander.expand_entities(owned_station(json!({"station": "S3"})));

        assert_only_the_unlinked_station_is_written(&entities, |failure| matches!(failure, ExpanderError::Scope(ScopeError::Template(_))));
    }

    #[test]
    fn a_synthetic_expires_at_that_fails_to_render_leaves_out_the_synthetic_entity_and_its_link_and_writes_the_main_one() {
        let expander = station_expander("{{ station }}", "", r#"expiresAt: "{{ owner_until + 1 }}","#);

        let entities = expander.expand_entities(owned_station(json!({"station": "S3"})));

        assert_only_the_unlinked_station_is_written(&entities, |failure| matches!(failure, ExpanderError::Expiry(_)));
    }

    #[test]
    fn a_synthetic_identity_that_resolves_to_nothing_leaves_out_the_synthetic_entity_and_its_link_without_a_failure() {
        let expander = station_expander("{{ station }}", "", "");

        let entities = expander.expand_entities(record(json!({"station": "S1", "name": "Prater"})));

        assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S1"]);
        assert_eq!(entities.entity("urn:ngsi-ld:Station:S1").inner().parent_context(), &None);
        assert!(entities.failed.is_empty(), "{:?}", entities.failed);
        assert_eq!(expander.lost_links(), []);
    }

    #[test]
    fn a_synthetic_identity_that_fails_to_render_under_a_main_entity_that_is_not_written_is_the_failure_of_the_synthetic_entity() {
        let expander = aircraft_expander("{{ missing | split(pat=' ') }}");

        let entities = expander.expand_entities(record(json!({"0": "Beechcraft Baron", "1": "E7W"})));

        assert_eq!(entities.urns(), Vec::<String>::new());
        assert!(
            matches!(
                entities.failed.as_slice(),
                [ExpanderError::Urn(UrnError::Template(_)), ExpanderError::Urn(UrnError::GeneratedIdEmpty { .. })]
            ),
            "{:?}",
            entities.failed
        );
        assert_eq!(expander.lost_links(), []);
    }

    /// A `Mountain` mapping named by `mountain_name` whose `hasCountry` `ListRelationship` materialises
    /// one `Country` per token, each scoped by its own name.
    fn mountain_expander(mountain_name: &str) -> ExpanderUnderTest {
        expander(
            &r#"{
                version: "v4",
                dataModel: "Mountain",
                identity: { entityName: "MOUNTAIN_NAME" },
                attributes: {
                    hasCountry: {
                        type: "ListRelationship",
                        source: "{{ countries }}",
                        target: { entity: "Country" },
                        syntheticEntity: {
                            dataModel: "Country",
                            identity: { entityName: "{{ this[0] }}" },
                            scope: "/{{ this[0] }}",
                            attributes: { name: { source: "{{ this[0] }}" } },
                        },
                    },
                },
            }"#
            .replace("MOUNTAIN_NAME", mountain_name),
        )
    }

    #[test]
    fn a_main_entity_that_is_not_written_still_lets_each_token_s_synthetic_entity_of_a_list_relationship_be_written() {
        let expander = mountain_expander("{{ name }}");

        let entities = expander.expand_entities(record(json!({"countries": "Nepal, China"})));

        assert_eq!(entities.urns(), ["urn:ngsi-ld:Country:Nepal", "urn:ngsi-ld:Country:China"]);
        assert!(entities.written.iter().all(|country| country.inner().parent_context().is_none()));
        assert!(
            matches!(entities.failed.as_slice(), [ExpanderError::Urn(UrnError::GeneratedIdEmpty { .. })]),
            "{:?}",
            entities.failed
        );
    }

    #[test]
    fn a_token_whose_synthetic_entity_is_not_written_loses_only_its_own_link_of_the_list_relationship() {
        let expander = mountain_expander("M-{{ id }}");

        // A hyphen is no scope character (ETSI GS CIM 009 v1.9.1 clause 4.18), so `/Timor-Leste` is
        // no scope, while `Timor-Leste` is still an identifier.
        let entities = expander.expand_entities(record(json!({"id": 1, "countries": "Nepal, Timor-Leste"})));

        assert_eq!(entities.urns(), ["urn:ngsi-ld:Country:Nepal", "urn:ngsi-ld:Mountain:M-1"]);
        assert_eq!(child_urns(entities.entity("urn:ngsi-ld:Mountain:M-1")), ["urn:ngsi-ld:Country:Nepal"]);
        assert!(
            matches!(entities.failed.as_slice(), [ExpanderError::Scope(ScopeError::Invalid { .. })]),
            "{:?}",
            entities.failed
        );
    }

    fn child_urns(fragment: &Mapped<Fragment>) -> Vec<String> {
        fragment
            .inner()
            .parent_context()
            .as_ref()
            .expect("parent context")
            .iter()
            .map(|context| match context.urn() {
                ParentContextType::Child(child) => child.to_string(),
                ParentContextType::Parent(_) => panic!("expected a child context"),
            })
            .collect()
    }

    #[test]
    fn a_relationship_with_instances_mints_one_child_per_instance() {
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

    /// A `Route` whose `servesAirports` `ListRelationship` declares a departure instance read from `a`
    /// and an arrival instance read from `b` (ETSI GS CIM 009 v1.9.1 clause 4.5.5, EXAMPLE 19).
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
        assert_eq!(fragments[0].inner().parent_context(), &None);
        assert_eq!(expander.lost_links(), [("usesEquipment".to_string(), "urn:ngsi-ld:Route:R-1".to_string(), 1)]);
    }

    #[test]
    fn a_failing_per_token_synthetic_identity_template_drops_that_target_and_its_link_and_records_the_failure() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Mountain",
                identity: { entityName: "M-{{ id }}" },
                attributes: {
                    hasCountry: {
                        type: "ListRelationship",
                        source: "{{ countries }}",
                        target: { entity: "Country" },
                        syntheticEntity: {
                            dataModel: "Country",
                            identity: { entityName: "{{ missing | split(pat=' ') }}" },
                            attributes: { name: { source: "{{ this[0] }}" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "countries": "Nepal China"}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:Mountain:M-1");
        assert_eq!(fragments[0].inner().parent_context(), &None);
        assert_eq!(expander.lost_links(), [("hasCountry".to_string(), "urn:ngsi-ld:Mountain:M-1".to_string(), 2)]);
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
        assert_eq!(fragments[0].inner().parent_context(), &None);
        assert_eq!(expander.lost_links(), [("refRoad".to_string(), "urn:ngsi-ld:Thing:B".to_string(), 1)]);
    }

    #[test]
    fn a_relationship_source_resolving_to_nothing_drops_the_link_without_recording_a_failure() {
        let expander = thing_expander("{{ road }}");

        let fragments = expander.expand(record(json!({"id": "B", "name": "Beta", "road": null}))).unwrap();

        assert_eq!(fragments[0].inner().parent_context(), &None);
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
    fn route_equipment_expander() -> ExpanderUnderTest {
        expander(
            r#"{
                version: "v4",
                dataModel: "Route",
                identity: { entityName: "R-{{ id }}" },
                attributes: {
                    usesEquipment: { type: "ListRelationship", source: "{{ equipment }}", target: { entity: "Equipment" } },
                },
            }"#,
        )
    }

    #[test]
    fn a_list_relationship_drops_an_unmintable_token_of_delimited_text_and_links_the_rest() {
        let expander = route_equipment_expander();

        // `•` transliterates to `*`, which leaves no URN-safe character, so it names no target.
        let fragments = expander.expand(record(json!({"id": 1, "equipment": "744 • 777"}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:Route:R-1");
        assert_eq!(child_urns(&fragments[0]), ["urn:ngsi-ld:Equipment:744", "urn:ngsi-ld:Equipment:777"]);
    }

    #[test]
    fn a_list_relationship_drops_an_unmintable_array_element_and_links_the_rest() {
        let expander = route_equipment_expander();

        let fragments = expander.expand(record(json!({"id": 1, "equipment": ["744", "?", "777"]}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:Route:R-1");
        assert_eq!(child_urns(&fragments[0]), ["urn:ngsi-ld:Equipment:744", "urn:ngsi-ld:Equipment:777"]);
    }

    #[test]
    fn a_list_relationship_whose_composite_source_reads_a_missing_field_mints_no_objects_and_keeps_the_entity() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Route",
                identity: { entityName: "R-{{ id }}" },
                attributes: {
                    usesEquipment: { type: "ListRelationship", source: "Eq-{{ equipment }}", target: { entity: "Equipment" } },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:Route:R-1");
        assert_eq!(fragments[0].inner().parent_context(), &None);
    }

    #[test]
    fn a_list_relationship_with_a_synthetic_entity_skips_the_target_and_link_of_an_unmintable_token() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Mountain",
                identity: { entityName: "M-{{ id }}" },
                attributes: {
                    hasCountry: {
                        type: "ListRelationship",
                        source: "{{ countries }}",
                        target: { entity: "Country" },
                        syntheticEntity: {
                            dataModel: "Country",
                            identity: { entityName: "{{ this[0] }}" },
                            attributes: { name: { source: "{{ this[0] }}" } },
                        },
                    },
                },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "countries": "Nepal, •, China"}))).unwrap();

        let urns: Vec<String> = fragments.iter().map(urn).collect();
        assert_eq!(urns, ["urn:ngsi-ld:Country:Nepal", "urn:ngsi-ld:Country:China", "urn:ngsi-ld:Mountain:M-1"]);
        let mountain = fragments.iter().find(|fragment| urn(fragment) == "urn:ngsi-ld:Mountain:M-1").unwrap();
        assert_eq!(child_urns(mountain), ["urn:ngsi-ld:Country:Nepal", "urn:ngsi-ld:Country:China"]);
    }

    #[test]
    fn a_static_identity_with_varying_attributes_mints_the_identity_as_written_for_every_record() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "Sensor" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let first = expander.expand(record(json!({"temperature": 20}))).unwrap();
        let second = expander.expand(record(json!({"temperature": 21}))).unwrap();

        assert_eq!(urn(&first[0]), "urn:ngsi-ld:Sensor:Sensor");
        assert_eq!(urn(&second[0]), "urn:ngsi-ld:Sensor:Sensor");
    }

    fn collections_expander() -> ExpanderUnderTest {
        let mut runner = TemplateRunner::new();
        let camera = compiled(
            r#"{ version: "v4", dataModel: "Camera", identity: { entityName: "Cam-{{ id }}" }, attributes: { v: { source: "{{ v }}" } } }"#,
            &mut runner,
        );
        let sensor = compiled(
            r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "Sen-{{ id }}" }, attributes: { v: { source: "{{ v }}" } } }"#,
            &mut runner,
        );
        let resolver = runner.resolver();

        let mut mappings = CollectionRoutes::default();
        mappings.insert(CollectionName::from("Camera"), camera);
        mappings.insert(CollectionName::from("Flowcount"), sensor);
        ExpanderUnderTest {
            expander: GenericExpander::new(MappingRouter::Collections(mappings), resolver, RunVariables::none()),
            losses: ExpansionLosses::new(),
        }
    }

    #[test]
    fn a_single_router_applies_its_mapping_whether_or_not_a_collection_is_present() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "S-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let without = expander.expand(record(json!({"id": 1, "temperature": 20}))).unwrap();
        let with = expander
            .expand(record_in(Some(CollectionName::from("Ignored")), json!({"id": 2, "temperature": 21})))
            .unwrap();

        assert_eq!(urn(&without[0]), "urn:ngsi-ld:Sensor:S-1");
        assert_eq!(urn(&with[0]), "urn:ngsi-ld:Sensor:S-2");
    }

    #[test]
    fn a_collections_router_routes_each_label_to_its_own_mapping() {
        let expander = collections_expander();

        let camera = expander
            .expand(record_in(Some(CollectionName::from("Camera")), json!({"id": 7, "v": 1})))
            .unwrap();
        let flow = expander
            .expand(record_in(Some(CollectionName::from("Flowcount")), json!({"id": 9, "v": 2})))
            .unwrap();

        assert_eq!(urn(&camera[0]), "urn:ngsi-ld:Camera:Cam-7");
        assert_eq!(urn(&flow[0]), "urn:ngsi-ld:Sensor:Sen-9");
    }

    #[test]
    fn an_unmatched_label_fails_expansion() {
        let expander = collections_expander();
        let error = expander
            .expand(record_in(Some(CollectionName::from("Nope")), json!({"id": 1, "v": 1})))
            .unwrap_err();
        assert!(matches!(error, ExpanderError::UnmatchedCollection(name) if name == CollectionName::from("Nope")));
    }

    #[test]
    fn a_record_without_a_label_under_collections_fails_expansion() {
        let expander = collections_expander();
        let error = expander.expand(record(json!({"id": 1, "v": 1}))).unwrap_err();
        assert!(matches!(error, ExpanderError::CollectionMissing));
    }

    #[test]
    fn a_temporal_mapping_keeps_the_same_urn_across_records() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "Station" },
                attributes: {
                    temperature: {
                        source: "{{ temperature }}",
                        properties: { observedAt: { source: "{{ timestamp }}" } },
                    },
                },
            }"#,
        );

        let first = expander
            .expand(record(json!({"temperature": 20, "timestamp": "2026-04-03T22:00:20Z"})))
            .unwrap();
        let second = expander
            .expand(record(json!({"temperature": 21, "timestamp": "2026-04-03T22:05:20Z"})))
            .unwrap();

        assert_eq!(urn(&first[0]), "urn:ngsi-ld:AirQualityObserved:Station");
        assert_eq!(urn(&second[0]), "urn:ngsi-ld:AirQualityObserved:Station");
    }

    /// Every child edge of a fragment as a `(dotted-path, object-urn)` pair.
    fn edges(fragment: &Mapped<Fragment>) -> Vec<(String, String)> {
        fragment
            .inner()
            .parent_context()
            .as_ref()
            .map(|contexts| {
                contexts
                    .iter()
                    .filter_map(|context| match context.urn() {
                        ParentContextType::Child(child) => Some((context.key().to_string(), child.to_string())),
                        ParentContextType::Parent(_) => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn a_nested_relationship_sub_attribute_mints_a_child_under_a_two_segment_path() {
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
    fn a_nested_list_relationship_sub_attribute_mints_one_child_per_token() {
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

    #[test]
    fn a_mapping_without_nested_relationships_reports_false_and_mints_only_the_flat_edge() {
        let mut runner = TemplateRunner::new();
        let mapping = compiled(
            r#"{
                version: "v4",
                dataModel: "Station",
                identity: { entityName: "S-{{ id }}" },
                attributes: { refRoad: { source: "{{ road }}", type: "Relationship", target: { entity: "Road" } } },
            }"#,
            &mut runner,
        );
        assert!(!mapping.has_nested_relationships());
        let resolver = runner.resolver();
        let expander = ExpanderUnderTest {
            expander: GenericExpander::new(MappingRouter::Single(mapping), resolver, RunVariables::none()),
            losses: ExpansionLosses::new(),
        };

        let fragments = expander.expand(record(json!({"id": 1, "road": 9}))).unwrap();

        assert_eq!(edges(&fragments[0]), vec![("refRoad".to_string(), "urn:ngsi-ld:Road:9".to_string())]);
    }

    #[test]
    fn a_failing_identity_template_names_its_declaration_and_the_missing_field() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "{{ missing | upper }}" },
                attributes: { temperature: { source: "{{ t }}" } },
            }"#,
        );

        let error = expander.expand(record(json!({"t": 1}))).unwrap_err();

        assert!(matches!(error, ExpanderError::Urn(UrnError::Template(_))), "{error:?}");
        assert_eq!(
            error.to_string(),
            "The identity.entityName template in the mapping document at 'test.json5' could not be resolved"
        );
        let hint = error.source().expect("the hint is chained");
        assert_eq!(
            hint.to_string(),
            "`{{ missing | upper }}` reads `missing`, which this record does not have: guard it with `{% if missing %}…{% endif %}` or default it with `missing | default(value=…)`"
        );
        assert!(hint.source().expect("Tera's report is chained").to_string().starts_with("Tera: "));
    }
}
