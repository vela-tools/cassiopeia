use crate::{
    attribute::Attribute,
    ignored_key::IgnoredKey,
    lowering::{
        declaration_lowering::{DeclarationLowering, Relationships},
        properties_lowering::{QualifiedProperties, UnitCode, shared_properties},
        uri_lowering::{cleaned_identifier, link_to, source_templates},
    },
    mapping::Mapping,
    scope::Scope,
    synthetic_entity::SyntheticEntity,
};
use cassiopeia_mapping::{
    declaration_site::DeclaringEntity,
    document::{
        attribute_declaration::AttributeDeclaration,
        attribute_instances::AttributeInstances,
        each_declaration::EachDeclaration,
        entity_label::EntityLabel,
        entity_template::EntityTemplate,
        item_binding::ItemBinding,
        item_source::ItemSource,
        list_relationship_declaration::ListRelationshipDeclaration,
        mapping_document::MappingDocument,
        object_list_declaration::ObjectListDeclaration,
        relationship_declaration::RelationshipDeclaration,
        relationship_objects::RelationshipObjects,
        scope_declaration::ScopeDeclaration,
        template_form::Written,
        v4_declarer::V4Declarer,
    },
    error::Result,
    template::template_namespaces::TemplateNamespaces,
};
use cassiopeia_ngsi_ld::{
    data_model::DataModel,
    data_models::DataModels,
    entity::{attribute::NgsiLdAttributeKind, entity_types::EntityTypes, name::NameBuf},
};
use indexmap::IndexMap;
use vec1::{Vec1, vec1};

/// A synthetic entity a top-level relationship of the document declares, with the label of the
/// entity template it lowers to.
struct Peer<'m> {
    /// The label of the peer's entity template.
    label: EntityLabel,
    /// The declaring relationship's name.
    name: &'m NameBuf,
    /// The declaring relationship.
    relationship: &'m Attribute,
    /// The synthetic entity it declares.
    synthetic: &'m SyntheticEntity,
}

/// The labels taken so far, so no two entity templates share one.
#[derive(Default)]
struct Labels(Vec<EntityLabel>);

impl Labels {
    /// Takes `label`, or, when it is taken, the first of `label_2`, `label_3` and so on that is not.
    fn claim(&mut self, label: &EntityLabel) -> EntityLabel {
        // The claimed label is grown by a suffix while the label it starts from names the template.
        let mut claimed = label.clone();
        let mut ordinal = 1;
        while self.0.contains(&claimed) {
            ordinal += 1;
            claimed = label.numbered(ordinal);
        }
        // The list keeps its own copy of every label it hands out.
        self.0.push(claimed.clone());
        claimed
    }
}

/// Lowers a checked v4 document into a mapping document of the model, and lists the constructs
/// lowering dropped because the specification defines them nowhere, each once.
///
/// The document's entity becomes one entity template, labelled after its type with the first
/// letter lowercased. Each synthetic entity a top-level relationship declares becomes a peer
/// template, labelled after the relationship and placed before the document's own, in the order of
/// the relationships, so the entities of a record come out in the order v4 wrote them.
///
/// # Errors
/// Returns the [`MappingError`](cassiopeia_mapping::error::MappingError) a conversion resolves to
/// when it cannot run, which checking the document refused already.
pub(crate) fn lower(mapping: &Mapping) -> Result<(MappingDocument, Vec<IgnoredKey>)> {
    let mut findings = Vec::new();
    let mut labels = Labels::default();
    let main = labels.claim(&EntityLabel::spelled_from(&lowercase_first(mapping.data_model().entity_type())));
    let peers: Vec<Peer<'_>> = mapping
        .attributes()
        .iter()
        .filter_map(|(name, relationship)| {
            let synthetic = relationship.synthetic_entity().as_deref()?;
            Some(Peer {
                label: labels.claim(&EntityLabel::spelled_from(name.as_str())),
                name,
                relationship,
                synthetic,
            })
        })
        .collect();

    let mut entities = IndexMap::with_capacity(peers.len() + 1);
    for peer in &peers {
        if let Some(template) = lower_peer(peer, &main, &mut findings)? {
            // The document owns its labels, as the label list does.
            entities.insert(peer.label.clone(), template);
        }
    }
    let template = lower_main(mapping, &peers, &mut findings)?;
    entities.insert(main, template);

    let mut distinct: Vec<IgnoredKey> = Vec::with_capacity(findings.len());
    for finding in findings {
        if !distinct.contains(&finding) {
            distinct.push(finding);
        }
    }
    Ok((MappingDocument::new(TemplateNamespaces::V4, entities), distinct))
}

/// `name` with its first letter lowercased, as the label of the document's own entity spells its
/// type.
fn lowercase_first(name: &NameBuf) -> String {
    let mut characters = name.as_str().chars();
    characters
        .next()
        .map(|first| first.to_lowercase().chain(characters).collect())
        .unwrap_or_default()
}

/// The `scope` a v4 scope lowers to: none for an empty list, which gives no scope.
fn scope(scope: Option<&Scope>) -> Option<ScopeDeclaration> {
    match scope? {
        // The model owns its templates, held apart from the document they are read from.
        Scope::Single(template) => Some(ScopeDeclaration::new(vec1![template.clone()])),
        Scope::Multiple(templates) => Vec1::try_from_vec(templates.clone()).ok().map(ScopeDeclaration::new),
    }
}

/// Lowers the document's own entity: every attribute, and a relationship declaring a synthetic
/// entity as a link to the entities its peer template produces.
fn lower_main(mapping: &Mapping, peers: &[Peer<'_>], findings: &mut Vec<IgnoredKey>) -> Result<EntityTemplate> {
    let mut lowering = DeclarationLowering::new(DeclaringEntity::Main, Relationships::Linked, findings);
    let mut attributes = IndexMap::with_capacity(mapping.attributes().len());
    for (name, attribute) in mapping.attributes() {
        let lowered = match peers.iter().find(|peer| peer.name == name) {
            Some(peer) => link(&mut lowering, peer)?,
            None => lowering.attribute(name, attribute)?,
        };
        if let Some(lowered) = lowered {
            // The model owns its names, held apart from the document they are read from.
            attributes.insert(name.clone(), lowered);
        }
    }
    let entity_type = mapping.data_model().entity_type();
    Ok(EntityTemplate::builder()
        // The model owns its values, held apart from the document, whose findings are read after the lowering.
        .id(cleaned_identifier(entity_type, vec1![mapping.identity().entity_name().clone()]))
        .entity_type(EntityTypes::from(entity_type.clone()))
        .data_models(data_models(mapping.data_model()))
        .scope(scope(mapping.scope().as_ref()))
        .expires_at(mapping.expires_at().clone())
        .attributes(attributes)
        .build())
}

/// The data models an entity of a mapping format v4 `dataModel` follows: the one model a qualified
/// identifier names, or none for an unqualified one, which names no repository and so no model. The
/// schema of an entity following none is looked up at the root of the schemas folder by its type,
/// as mapping format v4 always looked an unqualified model's schema up.
fn data_models(data_model: &DataModel) -> DataModels {
    match data_model {
        // The template owns its models, held apart from the document they are read from.
        DataModel::Qualified(model) => DataModels::from(vec1![model.clone()]),
        DataModel::Unqualified { .. } => DataModels::default(),
    }
}

/// Lowers a relationship declaring a synthetic entity into the link to what its peer template
/// produces: `{{ ids.<label> }}`, one object, or one per token for a `ListRelationship` with a
/// `target`. One declaring instances links nothing, as v4 links none of its instances.
fn link(lowering: &mut DeclarationLowering<'_>, peer: &Peer<'_>) -> Result<Option<AttributeInstances<Written>>> {
    let relationship = peer.relationship;
    if relationship.instances().is_some() {
        return Ok(None);
    }
    let QualifiedProperties {
        qualifiers, sub_attributes, ..
    } = lowering.qualified(None, peer.name, &shared_properties(relationship), UnitCode::Dropped)?;
    // The model owns its names, held apart from the document they are read from.
    let object_type = relationship.target().as_ref().map(|target| target.entity().entity_type().clone());
    let declaration = match relationship.kind() {
        NgsiLdAttributeKind::ListRelationship => AttributeDeclaration::ListRelationship(
            ListRelationshipDeclaration::builder()
                .object_list(ObjectListDeclaration::Template(link_to(&peer.label)))
                .object_type(object_type.map(EntityTypes::from))
                .qualifiers(qualifiers)
                .sub_attributes(sub_attributes)
                .build(),
        ),
        // Loading the document keeps a synthetic entity on a relationship alone.
        NgsiLdAttributeKind::Relationship
        | NgsiLdAttributeKind::Property
        | NgsiLdAttributeKind::GeoProperty
        | NgsiLdAttributeKind::LanguageProperty
        | NgsiLdAttributeKind::VocabProperty
        | NgsiLdAttributeKind::ListProperty
        | NgsiLdAttributeKind::JsonProperty => AttributeDeclaration::Relationship(
            RelationshipDeclaration::builder()
                .object(RelationshipObjects::One(link_to(&peer.label)))
                .object_type(object_type.map(EntityTypes::from))
                .qualifiers(qualifiers)
                .sub_attributes(sub_attributes)
                .build(),
        ),
    };
    Ok(Some(AttributeInstances::Single(Box::new(declaration))))
}

/// Lowers a synthetic entity into the peer template its declaring relationship links to, or `None`
/// when the relationship names no entity on any record.
///
/// A `ListRelationship` with a `target` produces one entity per token of its source, each reading
/// its token as `this[0]`. Any other declaring relationship produces one entity per record, only when
/// its own object, if it declares one, renders. The synthetic entity's relationships link nothing,
/// as v4 builds no object for them, and are left out.
fn lower_peer(peer: &Peer<'_>, main: &EntityLabel, findings: &mut Vec<IgnoredKey>) -> Result<Option<EntityTemplate>> {
    let relationship = peer.relationship;
    let per_token = matches!(relationship.kind(), NgsiLdAttributeKind::ListRelationship) && relationship.target().is_some();
    let source = source_templates(relationship.source().as_ref());
    let (each, gate) = if per_token {
        let Some(tokens) = source else {
            return Ok(None);
        };
        (Some(EachDeclaration::new(ItemSource::V4Tokens(tokens), ItemBinding::PositionalRecord)), None)
    } else {
        let gate = relationship
            .target()
            .as_ref()
            .zip(source)
            .map(|(target, source)| cleaned_identifier(target.entity().entity_type(), source));
        (None, gate)
    };

    let synthetic = peer.synthetic;
    // The finding names the synthetic entity by its relationship, which it owns past the lowering.
    let mut lowering = DeclarationLowering::new(DeclaringEntity::Synthetic(peer.name.clone()), Relationships::Inert, findings);
    let mut attributes = IndexMap::with_capacity(synthetic.attributes().len());
    for (name, attribute) in synthetic.attributes() {
        if let Some(lowered) = lowering.attribute(name, attribute)? {
            // The model owns its names, held apart from the document they are read from.
            attributes.insert(name.clone(), lowered);
        }
    }
    let entity_type = synthetic.data_model().entity_type();
    Ok(Some(
        EntityTemplate::builder()
            // The model owns its values, held apart from the document, whose findings are read after the lowering.
            .id(cleaned_identifier(entity_type, vec1![synthetic.identity().entity_name().clone()]))
            .entity_type(EntityTypes::from(entity_type.clone()))
            .data_models(data_models(synthetic.data_model()))
            .scope(scope(synthetic.scope().as_ref()))
            .expires_at(synthetic.expires_at().clone())
            .each(each)
            // The declarer owns the labels and names it refers to.
            .declarer(Some(V4Declarer::new(main.clone(), peer.name.clone(), gate)))
            .attributes(attributes)
            .build(),
    ))
}

#[cfg(test)]
mod tests {
    use crate::{
        ignored_key::{IgnoredKey, IgnoredKeyKind, IneffectiveKey, QualifierMember},
        lowering::document_lowering::lower,
        mapping::Mapping,
    };
    use cassiopeia_geometry::{geometry::GeometryKind, target::GeometryTarget};
    use cassiopeia_mapping::{
        conversion::{
            json_conversion::JsonConversion,
            property_conversion::PropertyConversion,
            value_reading::{IdentifierReading, ValueReading},
        },
        document::{
            attribute_declaration::AttributeDeclaration,
            attribute_instances::AttributeInstances,
            entity_label::EntityLabel,
            entity_template::EntityTemplate,
            item_binding::ItemBinding,
            item_source::ItemSource,
            mapping_document::MappingDocument,
            member_declaration::MemberDeclaration,
            object_list_declaration::ObjectListDeclaration,
            qualifiers::QualifierDeclaration,
            scope_declaration::ScopeDeclaration,
            template_form::Written,
            value_declaration::ValueDeclaration,
            vocab_property_declaration::VocabPropertyValue,
        },
        template::{
            TemplateSource,
            filter::direct_filter::DirectFilter,
            run_variables::RunVariables,
            runner::TemplateRunner,
            template_input::TemplateInput,
            template_namespaces::TemplateNamespaces,
            uri::{
                filter_section::FilterSection,
                insertion::Insertion,
                uri_part::UriPart,
                uri_template::{UriForm, UriTemplate},
            },
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::{
        entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri, value_type::ValueType},
        value::types::TemporalValueType,
    };
    use cassiopeia_uri_template::uri_text::UriText;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{path::Path, sync::Arc};
    use vec1::vec1;

    /// The document a `Thing` mapping declaring `attributes` lowers to, with what lowering dropped.
    fn lowered(attributes: &str) -> (MappingDocument, Vec<IgnoredKey>) {
        let document = format!(r#"{{ version: "v4", dataModel: "Thing", identity: {{ entityName: "{{{{ id }}}}" }}, attributes: {attributes} }}"#);
        lower(&Mapping::from_json5(&document, Path::new("thing.json5")).unwrap()).unwrap()
    }

    /// The entity template labelled `label`.
    fn template<'a>(document: &'a MappingDocument, label: &str) -> &'a EntityTemplate {
        &document.entities()[label]
    }

    /// The one declaration of the attribute `name` of the template labelled `label`.
    fn declaration<'a>(document: &'a MappingDocument, label: &str, name: &str) -> &'a AttributeDeclaration<Written> {
        template(document, label).attributes()[name].first()
    }

    /// The labels of the document's entity templates, in order.
    fn labels(document: &MappingDocument) -> Vec<&str> {
        document.entities().keys().map(EntityLabel::as_str).collect()
    }

    /// The literal part `text`.
    fn literal(text: &str) -> UriPart {
        UriPart::Literal(UriText::new(text).unwrap())
    }

    #[test]
    fn a_document_lowers_to_one_template_labelled_after_its_type_holding_its_entity_members() {
        let document = r#"{
            version: "v4",
            dataModel: "dataModel.Weather/WeatherObserved",
            identity: { entityName: "{{ station_id }}" },
            scope: "/{{ city }}",
            expiresAt: "{{ until }}",
            attributes: { temperature: { source: "{{ t }}" } },
        }"#;
        let (document, findings) = lower(&Mapping::from_json5(document, Path::new("w.json5")).unwrap()).unwrap();

        assert_eq!(labels(&document), ["weatherObserved"]);
        let template = template(&document, "weatherObserved");
        assert_eq!(
            template.data_models().iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["dataModel.Weather/WeatherObserved"]
        );
        assert_eq!(template.entity_type().to_string(), "WeatherObserved");
        assert_eq!(template.scope(), &Some(ScopeDeclaration::new(vec1![TemplateSource::new("/{{ city }}")])));
        assert_eq!(template.expires_at(), &Some(TemplateSource::new("{{ until }}")));
        assert_eq!(document.namespaces(), TemplateNamespaces::V4);
        assert_eq!(findings, []);
    }

    #[test]
    fn an_unqualified_data_model_lowers_to_no_model_of_the_type_it_names() {
        let document = r#"{ version: "v4", dataModel: "WeatherObserved", identity: { entityName: "{{ station_id }}" }, attributes: {} }"#;
        let (document, _) = lower(&Mapping::from_json5(document, Path::new("w.json5")).unwrap()).unwrap();
        let template = template(&document, "weatherObserved");

        assert!(template.data_models().is_empty());
        assert_eq!(template.entity_type().to_string(), "WeatherObserved");
    }

    #[test]
    fn a_synthetic_entity_lowers_its_qualified_data_model_like_the_main_entity() {
        let (document, _) = lowered(
            r#"{
                owner: {
                    type: "Relationship",
                    source: "{{ owner }}",
                    syntheticEntity: { dataModel: "dataModel.Organization/Organization", identity: { entityName: "{{ owner }}" }, attributes: {} },
                },
            }"#,
        );
        let peer = template(&document, "owner");

        assert_eq!(
            peer.data_models().iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["dataModel.Organization/Organization"]
        );
        assert_eq!(peer.entity_type().to_string(), "Organization");
        assert!(template(&document, "thing").data_models().is_empty());
    }

    #[test]
    fn an_entity_name_lowers_to_the_identifier_v4_cleans_it_into() {
        let document = r#"{ version: "v4", dataModel: "WeatherObserved", identity: { entityName: "{{ station_id }}" }, attributes: {} }"#;
        let (document, _) = lower(&Mapping::from_json5(document, Path::new("w.json5")).unwrap()).unwrap();
        let id = template(&document, "weatherObserved").id();

        assert_eq!(
            id,
            &UriTemplate::new(
                UriForm::Composite(vec1![
                    literal("urn:ngsi-ld:WeatherObserved:"),
                    UriPart::Section(FilterSection::new(DirectFilter::AsciiId, vec1![TemplateSource::new("{{ station_id }}")])),
                ]),
                TemplateNamespaces::V4,
            )
        );

        let mut runner = TemplateRunner::new();
        let compiled = runner
            .compile_uri(id, &TemplateLocation::new(Arc::from(Path::new("w.json5")), TemplateSite::EntityName))
            .unwrap();
        let render = |station: &str| {
            let record = json!({ "station_id": station });
            runner
                .resolver()
                .resolve_uri(&compiled, TemplateInput::new(&record, &RunVariables::none()))
                .unwrap()
        };
        assert_eq!(render("E 7/W"), Some(NgsiLdUri::parse("urn:ngsi-ld:WeatherObserved:E7W".to_owned()).unwrap()));
        assert_eq!(render("-"), None);
    }

    #[test]
    fn each_transformation_lowers_to_the_reading_of_its_type() {
        let (document, _) = lowered(
            r#"{
                name: { source: "{{ name }}" },
                level: { source: "{{ level }}", transformation: "float" },
                since: { source: "{{ since }}", transformation: "datetime" },
                parts: { source: ["{{ a }}", "{{ b }}"], transformation: "array" },
                location: { type: "GeoProperty", source: "{{ geometry }}", transformation: "point" },
                payload: { type: "JsonProperty", source: "{{ payload }}" },
                category: { type: "VocabProperty", source: "{{ category }}" },
            }"#,
        );
        let property = |name| {
            if let AttributeDeclaration::Property(property) = declaration(&document, "thing", name) {
                Some(property.value().reading())
            } else {
                None
            }
        };

        assert_eq!(property("name"), Some(PropertyConversion::One(ValueReading::Text)));
        assert_eq!(property("level"), Some(PropertyConversion::One(ValueReading::Float)));
        assert_eq!(
            property("since"),
            Some(PropertyConversion::One(ValueReading::Temporal(TemporalValueType::DateTime)))
        );
        assert_eq!(property("parts"), Some(PropertyConversion::Array));
        assert!(matches!(
            declaration(&document, "thing", "location"),
            AttributeDeclaration::GeoProperty(geo) if geo.value().target() == GeometryTarget::Coerce(GeometryKind::Point)
        ));
        assert!(matches!(
            declaration(&document, "thing", "payload"),
            AttributeDeclaration::JsonProperty(json) if json.value().reading() == JsonConversion::Json
        ));
        assert!(matches!(
            declaration(&document, "thing", "category"),
            AttributeDeclaration::VocabProperty(vocab) if matches!(vocab.value(), VocabPropertyValue::V4 { reading: IdentifierReading::Iri, .. })
        ));
    }

    #[test]
    fn the_qualifiers_among_properties_are_typed_and_the_rest_are_sub_attributes_in_order() {
        let (document, _) = lowered(
            r#"{
                temperature: {
                    source: "{{ t }}",
                    properties: {
                        observedAt: { source: "{{ ts }}" },
                        unitCode: { source: "CEL" },
                        accuracy: { source: "{{ a }}" },
                    },
                },
            }"#,
        );
        let AttributeDeclaration::Property(temperature) = declaration(&document, "thing", "temperature") else {
            panic!("a Property");
        };

        assert_eq!(
            temperature.qualifiers().observed_at().as_ref().map(QualifierDeclaration::value),
            Some(&ValueDeclaration::Template(TemplateSource::new("{{ ts }}")))
        );
        assert_eq!(
            temperature.unit_code().as_ref().map(QualifierDeclaration::value),
            Some(&ValueDeclaration::Template(TemplateSource::new("CEL")))
        );
        assert_eq!(temperature.sub_attributes().keys().map(NameBuf::as_str).collect::<Vec<_>>(), ["accuracy"]);
    }

    #[test]
    fn each_instance_overlays_its_own_properties_and_value_type_on_the_shared_ones() {
        let (document, _) = lowered(
            r#"{
                forecast: {
                    transformation: "float",
                    valueType: "Number",
                    properties: { observedAt: { source: "{{ shared_time }}" }, accuracy: { source: "{{ a }}" } },
                    instances: [
                        { source: "{{ ecmwf }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:ecmwf" }, observedAt: { source: "{{ own_time }}" } } },
                        { source: "{{ gfs }}", valueType: "Measurement" },
                    ],
                },
            }"#,
        );
        let AttributeInstances::Multiple(instances) = &template(&document, "thing").attributes()["forecast"] else {
            panic!("instances");
        };
        let [AttributeDeclaration::Property(first), AttributeDeclaration::Property(second)] = instances.as_slice() else {
            panic!("two Property instances");
        };

        assert_eq!(
            first.qualifiers().observed_at().as_ref().map(QualifierDeclaration::value),
            Some(&ValueDeclaration::Template(TemplateSource::new("{{ own_time }}")))
        );
        assert!(first.qualifiers().dataset_id().is_some());
        assert_eq!(first.sub_attributes().keys().map(NameBuf::as_str).collect::<Vec<_>>(), ["accuracy"]);
        assert_eq!(first.value_type().as_ref().map(ValueType::as_str), Some("Number"));
        assert_eq!(
            second.qualifiers().observed_at().as_ref().map(QualifierDeclaration::value),
            Some(&ValueDeclaration::Template(TemplateSource::new("{{ shared_time }}")))
        );
        assert_eq!(second.value_type().as_ref().map(ValueType::as_str), Some("Measurement"));
        assert_eq!(first.value().value(), &ValueDeclaration::Template(TemplateSource::new("{{ ecmwf }}")));
    }

    #[test]
    fn nested_mappings_build_a_value_member_by_member_with_their_own_readings() {
        let (document, _) = lowered(
            r#"{
                address: {
                    mappings: {
                        street: { source: "{{ street }}" },
                        geo: { mappings: { lat: { source: "{{ lat }}", transformation: "float" } } },
                    },
                },
            }"#,
        );
        let AttributeDeclaration::Property(address) = declaration(&document, "thing", "address") else {
            panic!("a Property");
        };
        let ValueDeclaration::Members(members) = address.value().value() else {
            panic!("members");
        };
        let Some(MemberDeclaration::Property(geo)) = members.get("geo") else {
            panic!("a member");
        };
        let ValueDeclaration::Members(inner) = geo.value() else {
            panic!("nested members");
        };

        assert_eq!(address.value().reading(), PropertyConversion::One(ValueReading::Object));
        assert!(matches!(members.get("street"), Some(MemberDeclaration::Property(street)) if street.reading() == PropertyConversion::One(ValueReading::Text)));
        assert!(matches!(inner.get("lat"), Some(MemberDeclaration::Property(lat)) if lat.reading() == PropertyConversion::One(ValueReading::Float)));
    }

    #[test]
    fn a_relationship_lowers_to_the_object_v4_builds_from_its_target_and_source() {
        let (document, _) = lowered(r#"{ refDevice: { type: "Relationship", source: "{{ d }}", target: { entity: "Device" } } }"#);
        let AttributeDeclaration::Relationship(relationship) = declaration(&document, "thing", "refDevice") else {
            panic!("a Relationship");
        };

        assert_eq!(
            relationship.object().templates(),
            &[UriTemplate::new(
                UriForm::Composite(vec1![
                    literal("urn:ngsi-ld:Device:"),
                    UriPart::Section(FilterSection::new(DirectFilter::AsciiId, vec1![TemplateSource::new("{{ d }}")])),
                ]),
                TemplateNamespaces::V4,
            )]
        );
        assert_eq!(relationship.object_type().as_ref().map(ToString::to_string).as_deref(), Some("Device"));
    }

    #[test]
    fn a_list_relationship_lowers_to_one_object_per_token_of_its_source() {
        let (document, _) = lowered(r#"{ refCodes: { type: "ListRelationship", source: "{{ codes }}", target: { entity: "T" } } }"#);
        let AttributeDeclaration::ListRelationship(relationship) = declaration(&document, "thing", "refCodes") else {
            panic!("a ListRelationship");
        };

        assert_eq!(
            relationship.object_list(),
            &ObjectListDeclaration::Each {
                items: ItemSource::V4Tokens(vec1![TemplateSource::new("{{ codes }}")]),
                object: UriTemplate::new(
                    UriForm::Composite(vec1![
                        literal("urn:ngsi-ld:T:"),
                        UriPart::Expression {
                            template: TemplateSource::new("{{ item | ascii_id }}"),
                            insertion: Insertion::Encoded,
                        },
                    ]),
                    TemplateNamespaces::Entities,
                ),
            }
        );
    }

    #[test]
    fn a_synthetic_entity_on_a_relationship_is_a_peer_template_its_relationship_links_to() {
        let (document, _) = lowered(
            r#"{
                owner: {
                    type: "Relationship",
                    source: "{{ owner }}",
                    target: { entity: "Organization" },
                    syntheticEntity: { dataModel: "Organization", identity: { entityName: "{{ owner }}" }, attributes: { name: { source: "{{ owner_name }}" } } },
                },
            }"#,
        );
        let AttributeDeclaration::Relationship(owner) = declaration(&document, "thing", "owner") else {
            panic!("a Relationship");
        };
        let peer = template(&document, "owner");
        let declarer = peer.declarer().as_ref().expect("the peer is declared by the relationship");

        assert_eq!(labels(&document), ["owner", "thing"]);
        assert_eq!(
            owner.object().templates(),
            &[UriTemplate::new(
                UriForm::Whole(TemplateSource::new("{{ ids.owner }}")),
                TemplateNamespaces::Entities
            )]
        );
        assert_eq!(declarer.entity().as_str(), "thing");
        assert_eq!(declarer.relationship().as_str(), "owner");
        assert!(declarer.gate().is_some());
        assert_eq!(peer.each(), &None);
    }

    #[test]
    fn a_synthetic_entity_on_a_list_relationship_with_a_target_is_one_peer_per_token() {
        let (document, _) = lowered(
            r#"{
                hasCountry: {
                    type: "ListRelationship",
                    source: "{{ countries }}",
                    target: { entity: "Country" },
                    syntheticEntity: { dataModel: "Country", identity: { entityName: "{{ this[0] }}" }, attributes: {} },
                },
            }"#,
        );
        let peer = template(&document, "hasCountry");
        let each = peer.each().as_ref().expect("one entity per token");
        let AttributeDeclaration::ListRelationship(link) = declaration(&document, "thing", "hasCountry") else {
            panic!("a ListRelationship");
        };

        assert_eq!(each.items(), &ItemSource::V4Tokens(vec1![TemplateSource::new("{{ countries }}")]));
        assert_eq!(each.binding(), ItemBinding::PositionalRecord);
        assert_eq!(peer.declarer().as_ref().and_then(|declarer| declarer.gate().as_ref()), None);
        assert_eq!(
            link.object_list(),
            &ObjectListDeclaration::Template(UriTemplate::new(
                UriForm::Whole(TemplateSource::new("{{ ids.hasCountry }}")),
                TemplateNamespaces::Entities
            ))
        );
    }

    #[test]
    fn two_peers_that_would_share_a_label_are_told_apart() {
        let document = r#"{
            version: "v4",
            dataModel: "Owner",
            identity: { entityName: "{{ id }}" },
            attributes: {
                owner: { type: "Relationship", syntheticEntity: { dataModel: "Organization", identity: { entityName: "{{ a }}" }, attributes: {} } },
                "owner_": { type: "Relationship", syntheticEntity: { dataModel: "Organization", identity: { entityName: "{{ b }}" }, attributes: {} } },
            },
        }"#;
        let (document, _) = lower(&Mapping::from_json5(document, Path::new("o.json5")).unwrap()).unwrap();

        assert_eq!(labels(&document), ["owner_2", "owner_", "owner"]);
    }

    #[test]
    fn two_peers_whose_attributes_spell_one_label_are_numbered_apart() {
        let document = r#"{
            version: "v4",
            dataModel: "Station",
            identity: { entityName: "{{ id }}" },
            attributes: {
                "ref:owner": { type: "Relationship", syntheticEntity: { dataModel: "Organization", identity: { entityName: "{{ a }}" }, attributes: {} } },
                ref_owner: { type: "Relationship", syntheticEntity: { dataModel: "Organization", identity: { entityName: "{{ b }}" }, attributes: {} } },
            },
        }"#;
        let (document, _) = lower(&Mapping::from_json5(document, Path::new("o.json5")).unwrap()).unwrap();

        assert_eq!(labels(&document), ["ref_owner", "ref_owner_2", "station"]);
    }

    /// What `findings` name: each declaration and the key it holds without effect.
    fn dropped(findings: &[IgnoredKey]) -> Vec<(String, IneffectiveKey)> {
        findings
            .iter()
            .map(|finding| match finding.kind() {
                IgnoredKeyKind::WithoutEffect(key) => (finding.site().to_string(), *key),
                IgnoredKeyKind::Unknown(key) => panic!("unexpected unknown key {key}"),
            })
            .collect()
    }

    #[test]
    fn each_construct_the_specification_defines_nowhere_is_dropped_with_a_finding_naming_it() {
        let (document, findings) = lowered(
            r#"{
                location: { type: "GeoProperty", source: "{{ g }}", properties: { unitCode: { source: "MTR" } } },
                reading: {
                    source: "{{ r }}",
                    properties: {
                        observedAt: { type: "GeoProperty", source: "{{ ts }}", valueType: "DateTime", target: { entity: "X" } },
                        expiresAt: { transformation: "datetime" },
                    },
                },
                address: {
                    mappings: {
                        street: { source: "{{ street }}", properties: { accuracy: { source: "1" } } },
                        owner: { type: "Relationship", source: "{{ o }}", target: { entity: "Person" } },
                    },
                },
                label: { type: "LanguageProperty", languageMap: { en: { source: "{{ en }}", properties: { note: { source: "x" } } } } },
                refNothing: { type: "Relationship", source: "{{ n }}" },
                refSourceless: { type: "Relationship", target: { entity: "Building" } },
                refInstances: {
                    type: "Relationship",
                    target: { entity: "Building" },
                    instances: [
                        { source: "{{ b }}" },
                        { properties: { datasetId: { source: "urn:ngsi-ld:Dataset:former" } } },
                    ],
                },
                refListInstances: {
                    type: "ListRelationship",
                    target: { entity: "Building" },
                    instances: [
                        { properties: { datasetId: { source: "urn:ngsi-ld:Dataset:former" } } },
                        { source: "{{ c }}" },
                    ],
                },
            }"#,
        );

        assert_eq!(
            dropped(&findings),
            [
                ("`location`".to_owned(), IneffectiveKey::UnitCode),
                ("`reading.observedAt`".to_owned(), IneffectiveKey::QualifierMember(QualifierMember::Type)),
                ("`reading.observedAt`".to_owned(), IneffectiveKey::QualifierMember(QualifierMember::Target)),
                ("`reading.observedAt`".to_owned(), IneffectiveKey::QualifierMember(QualifierMember::ValueType)),
                ("`reading.expiresAt`".to_owned(), IneffectiveKey::QualifierSource),
                ("`address[street]`".to_owned(), IneffectiveKey::ValueMemberProperties),
                ("`address[owner]`".to_owned(), IneffectiveKey::RelationshipMember),
                ("The languageMap entry `en` of `label`".to_owned(), IneffectiveKey::ValueMemberProperties),
                ("`refNothing`".to_owned(), IneffectiveKey::RelationshipTarget),
                ("`refSourceless`".to_owned(), IneffectiveKey::RelationshipSource),
                ("Instance 2 of `refInstances`".to_owned(), IneffectiveKey::RelationshipSource),
                ("Instance 1 of `refListInstances`".to_owned(), IneffectiveKey::RelationshipSource),
            ]
        );
        let attributes = template(&document, "thing").attributes();
        assert!(!attributes.contains_key("refNothing") && !attributes.contains_key("refSourceless"));
        assert!(
            matches!(declaration(&document, "thing", "reading"), AttributeDeclaration::Property(reading) if reading.qualifiers().observed_at().is_some() && reading.qualifiers().expires_at().is_none())
        );
        let AttributeDeclaration::Property(address) = declaration(&document, "thing", "address") else {
            panic!("a Property");
        };
        assert!(matches!(address.value().value(), ValueDeclaration::Members(members) if members.keys().map(NameBuf::as_str).eq(["street"])));
    }

    #[test]
    fn the_relationships_of_a_synthetic_entity_link_nothing_and_are_left_out() {
        let (document, findings) = lowered(
            r#"{
                owner: {
                    type: "Relationship",
                    syntheticEntity: {
                        dataModel: "Organization",
                        identity: { entityName: "{{ owner }}" },
                        attributes: { parent: { type: "Relationship", source: "{{ parent }}", target: { entity: "Organization" } }, name: { source: "{{ n }}" } },
                    },
                },
            }"#,
        );

        assert_eq!(
            template(&document, "owner").attributes().keys().map(NameBuf::as_str).collect::<Vec<_>>(),
            ["name"]
        );
        assert_eq!(findings, []);
    }
}
