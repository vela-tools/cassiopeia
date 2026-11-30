use crate::{
    attribute::{Attribute, instance::AttributeInstance},
    conversion::Conversion,
    conversion_resolution::{conversion_of, shape_of},
    ignored_key::{IgnoredKey, IgnoredKeyKind, IneffectiveKey},
    lowering::{
        properties_lowering::{QualifiedProperties, UnitCode, instance_properties, shared_properties},
        uri_lowering::{cleaned_identifier, item_identifier, source_templates},
        value_lowering::ValueInput,
    },
};
use cassiopeia_geometry::target::GeometryTarget;
use cassiopeia_mapping::{
    conversion::{json_conversion::JsonConversion, list_conversion::ListConversion, property_conversion::PropertyConversion, value_reading::IdentifierReading},
    declaration_site::{Declaration, DeclarationSite, DeclaringEntity, InstancePosition},
    declaration_trail::DeclarationTrail,
    document::{
        attribute_declaration::AttributeDeclaration,
        attribute_instances::AttributeInstances,
        coordinate_reading::CoordinateReading,
        geo_property_declaration::{GeoPropertyDeclaration, GeoPropertyValue},
        item_source::ItemSource,
        json_property_declaration::{JsonPropertyDeclaration, JsonPropertyValue},
        language_map_reading::LanguageMapReading,
        language_property_declaration::LanguagePropertyDeclaration,
        list_property_declaration::{ListPropertyDeclaration, ListPropertyValue},
        list_relationship_declaration::ListRelationshipDeclaration,
        object_list_declaration::ObjectListDeclaration,
        property_declaration::{PropertyDeclaration, PropertyValue},
        relationship_declaration::RelationshipDeclaration,
        relationship_objects::RelationshipObjects,
        template_form::Written,
        vocab_property_declaration::{VocabPropertyDeclaration, VocabPropertyValue},
    },
    error::{MappingError, Result},
};
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, attribute_path::AttributePath, name::NameBuf, value_type::ValueType};
use indexmap::IndexMap;
use vec1::Vec1;

/// What the relationships of the entity being lowered do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Relationships {
    /// They link the entity to the entities their objects name, as the relationships of a v4
    /// document's own entity do.
    Linked,
    /// They link nothing, as the relationships of a v4 synthetic entity do, whose objects v4 never
    /// builds: they are left out.
    Inert,
}

/// How a declaration of one of the `Property` types reads its value, the conversion of a v4
/// declaration that is no relationship.
#[derive(Clone, Copy)]
enum ValueReading {
    /// A `Property`'s.
    Property(PropertyConversion),
    /// A `GeoProperty`'s.
    GeoProperty(GeometryTarget),
    /// A `ListProperty`'s.
    ListProperty(ListConversion),
    /// A `JsonProperty`'s.
    JsonProperty(JsonConversion),
    /// A `VocabProperty`'s.
    VocabProperty(IdentifierReading),
    /// A `LanguageProperty`'s.
    LanguageProperty,
}

/// Lowers the declarations of one entity of a v4 document into the model's typed declarations,
/// recording each construct that is dropped because the specification defines it nowhere.
pub(crate) struct DeclarationLowering<'f> {
    /// The entity whose declarations are lowered, which a finding names.
    entity: DeclaringEntity,
    /// What the entity's relationships do.
    relationships: Relationships,
    /// The constructs dropped so far, in document order.
    findings: &'f mut Vec<IgnoredKey>,
}

impl<'f> DeclarationLowering<'f> {
    /// Lowers the declarations of `entity`, whose relationships do as `relationships` says,
    /// recording dropped constructs into `findings`.
    pub(crate) const fn new(entity: DeclaringEntity, relationships: Relationships, findings: &'f mut Vec<IgnoredKey>) -> DeclarationLowering<'f> {
        DeclarationLowering {
            entity,
            relationships,
            findings,
        }
    }

    /// Records that the declaration `declaration` holds a construct without effect.
    pub(crate) fn drop_construct(&mut self, declaration: Declaration, key: IneffectiveKey) {
        // The finding owns its site, since it outlives the lowering that found it.
        let site = DeclarationSite::new(self.entity.clone(), declaration);
        self.findings.push(IgnoredKey::new(site, IgnoredKeyKind::WithoutEffect(key)));
    }

    /// Lowers the top-level attribute `name`: its declaration, or each of its instances, or `None`
    /// when nothing of it is left.
    ///
    /// # Errors
    /// Returns the [`MappingError`] a conversion resolves to when it cannot run, which loading the
    /// document refused already.
    pub(crate) fn attribute(&mut self, name: &NameBuf, attribute: &Attribute) -> Result<Option<AttributeInstances<Written>>> {
        let Some(instances) = attribute.instances() else {
            let shared = shared_properties(attribute);
            return Ok(self
                .declaration(None, name, attribute, ValueInput::Declared(attribute), &shared, attribute.value_type().as_ref())?
                .map(|declaration| AttributeInstances::Single(Box::new(declaration))));
        };
        let mut lowered = Vec::with_capacity(instances.len());
        for (index, instance) in instances.iter().enumerate() {
            let properties = instance_properties(attribute, instance);
            let value_type = instance.value_type().as_ref().or(attribute.value_type().as_ref());
            let declared = self.instance_declaration(name, attribute, index, instance, &properties, value_type)?;
            lowered.extend(declared);
        }
        Ok(Vec1::try_from_vec(lowered).ok().map(AttributeInstances::Multiple))
    }

    /// Lowers one instance of the attribute `name`, a linking relationship instance with a `target`
    /// and no `source` being dropped with a finding, since it names no entity; an inert one is
    /// dropped silently, as every relationship of a synthetic entity is.
    fn instance_declaration(
        &mut self,
        name: &NameBuf,
        attribute: &Attribute,
        index: usize,
        instance: &AttributeInstance,
        properties: &IndexMap<&NameBuf, &Attribute>,
        value_type: Option<&ValueType>,
    ) -> Result<Option<AttributeDeclaration<Written>>> {
        if matches!(attribute.kind(), NgsiLdAttributeKind::Relationship | NgsiLdAttributeKind::ListRelationship)
            && matches!(self.relationships, Relationships::Linked)
            && instance.source().is_none()
            && attribute.target().is_some()
        {
            self.drop_construct(
                Declaration::Instance {
                    // The finding owns its site, since it outlives the lowering that found it.
                    attribute: AttributePath::top_level(name.clone()),
                    position: InstancePosition::of_index(index),
                },
                IneffectiveKey::RelationshipSource,
            );
            return Ok(None);
        }
        self.declaration(None, name, attribute, ValueInput::Instance(instance), properties, value_type)
    }

    /// Lowers the declaration `name`, held beneath the declarations `owners` frames, reading its
    /// value from `input` and qualified by `properties`, or `None` when it is dropped.
    pub(crate) fn declaration(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        attribute: &Attribute,
        input: ValueInput<'_>,
        properties: &IndexMap<&NameBuf, &Attribute>,
        value_type: Option<&ValueType>,
    ) -> Result<Option<AttributeDeclaration<Written>>> {
        let kind = *attribute.kind();
        let conversion = conversion_of(name, attribute, shape_of(attribute), kind)?;
        let reading = match conversion {
            Conversion::Relationship => {
                return match self.relationships {
                    Relationships::Inert => Ok(None),
                    Relationships::Linked => self.relationship(owners, name, attribute, input, properties),
                };
            }
            Conversion::LanguageText => {
                return Err(MappingError::ShapeNotAdmitted {
                    // The error owns what it names, since it outlives the mapping it is met on.
                    attribute: name.clone(),
                    kind,
                    shape: shape_of(attribute),
                });
            }
            Conversion::Property(reading) => ValueReading::Property(reading),
            Conversion::GeoProperty(target) => ValueReading::GeoProperty(target),
            Conversion::ListProperty(reading) => ValueReading::ListProperty(reading),
            Conversion::JsonProperty(reading) => ValueReading::JsonProperty(reading),
            Conversion::VocabProperty(reading) => ValueReading::VocabProperty(reading),
            Conversion::LanguageProperty => ValueReading::LanguageProperty,
        };
        let unit_code = match reading {
            ValueReading::Property(_) => UnitCode::Kept,
            ValueReading::GeoProperty(_)
            | ValueReading::ListProperty(_)
            | ValueReading::JsonProperty(_)
            | ValueReading::VocabProperty(_)
            | ValueReading::LanguageProperty => UnitCode::Dropped,
        };
        let qualified = self.qualified(owners, name, properties, unit_code)?;
        let value_type = value_type.cloned();
        let geometry = attribute.geometry().unwrap_or_default();
        let QualifiedProperties {
            qualifiers,
            unit_code,
            sub_attributes,
        } = qualified;

        Ok(Some(match reading {
            ValueReading::Property(reading) => AttributeDeclaration::Property(
                PropertyDeclaration::builder()
                    .value(PropertyValue::new(self.value(owners, name, input)?, reading, geometry))
                    .value_type(value_type)
                    .unit_code(unit_code)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            ValueReading::GeoProperty(target) => AttributeDeclaration::GeoProperty(
                GeoPropertyDeclaration::builder()
                    .value(GeoPropertyValue::new(self.value(owners, name, input)?, target, geometry, CoordinateReading::V4))
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            ValueReading::ListProperty(reading) => AttributeDeclaration::ListProperty(
                ListPropertyDeclaration::builder()
                    .value(ListPropertyValue::new(self.value(owners, name, input)?, reading, geometry))
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            ValueReading::JsonProperty(reading) => AttributeDeclaration::JsonProperty(
                JsonPropertyDeclaration::builder()
                    .value(JsonPropertyValue::new(self.value(owners, name, input)?, reading))
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            ValueReading::VocabProperty(reading) => AttributeDeclaration::VocabProperty(
                VocabPropertyDeclaration::builder()
                    .value(VocabPropertyValue::V4 {
                        value: self.value(owners, name, input)?,
                        reading,
                    })
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            ValueReading::LanguageProperty => AttributeDeclaration::LanguageProperty(
                LanguagePropertyDeclaration::builder()
                    .value(self.language_value(owners, name, input)?)
                    .reading(LanguageMapReading::V4)
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
        }))
    }

    /// Lowers the relationship `name` of an entity whose relationships link, or `None` when it names
    /// no entity: without a `target` there is no entity type, and without a `source` no entity.
    fn relationship(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        attribute: &Attribute,
        input: ValueInput<'_>,
        properties: &IndexMap<&NameBuf, &Attribute>,
    ) -> Result<Option<AttributeDeclaration<Written>>> {
        let site = || Declaration::Attribute(DeclarationTrail::path_of(owners, name));
        let Some(target) = attribute.target() else {
            self.drop_construct(site(), IneffectiveKey::RelationshipTarget);
            return Ok(None);
        };
        let Some(source) = source_templates(input.source()) else {
            self.drop_construct(site(), IneffectiveKey::RelationshipSource);
            return Ok(None);
        };
        let target_type = target.entity().entity_type();
        let QualifiedProperties {
            qualifiers, sub_attributes, ..
        } = self.qualified(owners, name, properties, UnitCode::Dropped)?;
        Ok(Some(match attribute.kind() {
            NgsiLdAttributeKind::ListRelationship => AttributeDeclaration::ListRelationship(
                ListRelationshipDeclaration::builder()
                    .object_list(ObjectListDeclaration::Each {
                        items: ItemSource::V4Tokens(source),
                        object: item_identifier(target_type),
                    })
                    // The model owns its names, held apart from the document they are read from.
                    .object_type(Some(target_type.clone().into()))
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            NgsiLdAttributeKind::Relationship
            | NgsiLdAttributeKind::Property
            | NgsiLdAttributeKind::GeoProperty
            | NgsiLdAttributeKind::LanguageProperty
            | NgsiLdAttributeKind::VocabProperty
            | NgsiLdAttributeKind::ListProperty
            | NgsiLdAttributeKind::JsonProperty => AttributeDeclaration::Relationship(
                RelationshipDeclaration::builder()
                    .object(RelationshipObjects::One(cleaned_identifier(target_type, source)))
                    // The model owns its names, held apart from the document they are read from.
                    .object_type(Some(target_type.clone().into()))
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
        }))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        attribute::Attribute,
        ignored_key::{IgnoredKey, IneffectiveKey},
        lowering::{
            declaration_lowering::{DeclarationLowering, Relationships},
            lowering_fixture::{described, without_effect},
        },
        mapping::Mapping,
    };
    use cassiopeia_geometry::{
        geometry::GeometryKind,
        policy::GeometryPolicy,
        strategy::{Altitude, Winding},
        target::GeometryTarget,
    };
    use cassiopeia_mapping::{
        conversion::{
            json_conversion::JsonConversion,
            list_conversion::ListConversion,
            property_conversion::PropertyConversion,
            value_reading::{IdentifierReading, ValueReading},
        },
        declaration_site::DeclaringEntity,
        document::{
            attribute_declaration::AttributeDeclaration,
            attribute_instances::AttributeInstances,
            item_source::ItemSource,
            language_property_declaration::LanguageValue,
            object_list_declaration::ObjectListDeclaration,
            qualifiers::QualifierDeclaration,
            structured_value::StructuredValue,
            template_form::Written,
            value_declaration::ValueDeclaration,
            vocab_property_declaration::VocabPropertyValue,
        },
        error::MappingError,
        template::{
            TemplateSource,
            filter::direct_filter::DirectFilter,
            template_namespaces::TemplateNamespaces,
            uri::{
                filter_section::FilterSection,
                insertion::Insertion,
                uri_part::UriPart,
                uri_template::{UriForm, UriTemplate},
            },
        },
    };
    use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, name::NameBuf, value_type::ValueType};
    use cassiopeia_uri_template::uri_text::UriText;
    use pretty_assertions::assert_eq;
    use std::path::Path;
    use vec1::{Vec1, vec1};

    /// The v4 document of a `Thing` declaring `attributes`.
    fn mapping(attributes: &str) -> Mapping {
        let document = format!(r#"{{ version: "v4", dataModel: "Thing", identity: {{ entityName: "{{{{ id }}}}" }}, attributes: {attributes} }}"#);
        Mapping::from_json5(&document, Path::new("thing.json5")).unwrap()
    }

    /// What lowering the top-level attribute `name` of the document declaring `attributes` gives, as
    /// the main entity's relationships behave as `relationships` says, with what it dropped.
    fn lowered(attributes: &str, name: &str, relationships: Relationships) -> (Option<AttributeInstances<Written>>, Vec<IgnoredKey>) {
        let mapping = mapping(attributes);
        let mut findings = Vec::new();
        let lowered = DeclarationLowering::new(DeclaringEntity::Main, relationships, &mut findings)
            .attribute(&NameBuf::new(name).unwrap(), &mapping.attributes()[name])
            .unwrap();
        (lowered, findings)
    }

    /// The one declaration the attribute `name` of the document declaring `attributes` lowers to,
    /// which drops nothing.
    fn single(attributes: &str, name: &str) -> AttributeDeclaration<Written> {
        let (lowered, findings) = lowered(attributes, name, Relationships::Linked);
        assert_eq!(findings, []);
        let Some(AttributeInstances::Single(declaration)) = lowered else {
            panic!("one declaration");
        };
        *declaration
    }

    /// The literal part `text`.
    fn literal(text: &str) -> UriPart {
        UriPart::Literal(UriText::new(text).unwrap())
    }

    /// The identifier v4 builds for an entity of `entity_type` named by `templates`.
    fn identifier(entity_type: &str, templates: Vec1<TemplateSource>) -> UriTemplate {
        UriTemplate::new(
            UriForm::Composite(vec1![
                literal(&format!("urn:ngsi-ld:{entity_type}:")),
                UriPart::Section(FilterSection::new(DirectFilter::AsciiId, templates)),
            ]),
            TemplateNamespaces::V4,
        )
    }

    #[test]
    fn a_property_lowers_to_its_reading_value_type_and_unit_code() {
        let declaration = single(
            r#"{ level: { source: "{{ l }}", transformation: "float", valueType: "Number", properties: { unitCode: { source: "CEL" } } } }"#,
            "level",
        );
        let AttributeDeclaration::Property(property) = declaration else {
            panic!("a Property");
        };

        assert_eq!(
            property.value().value(),
            &ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new("{{ l }}")))
        );
        assert_eq!(property.value().reading(), PropertyConversion::One(ValueReading::Float));
        assert_eq!(property.value().geometry(), GeometryPolicy::default());
        assert_eq!(property.value_type().as_ref().map(ValueType::as_str), Some("Number"));
        assert_eq!(
            property.unit_code().as_ref().map(QualifierDeclaration::value),
            Some(&ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new("CEL"))))
        );
    }

    #[test]
    fn a_geo_property_lowers_to_its_target_value_type_and_geometry_policy() {
        let declaration = single(
            r#"{ location: { type: "GeoProperty", source: "{{ g }}", transformation: "point", valueType: "GeoShape", geometry: { winding: "keep", altitude: "drop" } } }"#,
            "location",
        );
        let AttributeDeclaration::GeoProperty(geo) = declaration else {
            panic!("a GeoProperty");
        };

        assert_eq!(
            geo.value().value(),
            &ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new("{{ g }}")))
        );
        assert_eq!(geo.value().target(), GeometryTarget::Coerce(GeometryKind::Point));
        assert_eq!(
            geo.value().geometry(),
            GeometryPolicy::builder().winding(Winding::Keep).altitude(Altitude::Drop).build()
        );
        assert_eq!(geo.value_type().as_ref().map(ValueType::as_str), Some("GeoShape"));
    }

    #[test]
    fn a_list_property_lowers_to_the_reading_of_each_item() {
        let declaration = single(
            r#"{ levels: { type: "ListProperty", source: ["{{ a }}", "{{ b }}"], transformation: "float", valueType: "Number" } }"#,
            "levels",
        );
        let AttributeDeclaration::ListProperty(list) = declaration else {
            panic!("a ListProperty");
        };

        assert_eq!(list.value().reading(), ListConversion::Each(ValueReading::Float));
        assert_eq!(list.value_type().as_ref().map(ValueType::as_str), Some("Number"));
    }

    #[test]
    fn a_json_property_lowers_to_the_reading_its_transformation_names() {
        let declaration = single(
            r#"{ payload: { type: "JsonProperty", source: "{{ p }}", transformation: "array" } }"#,
            "payload",
        );
        let AttributeDeclaration::JsonProperty(json) = declaration else {
            panic!("a JsonProperty");
        };

        assert_eq!(json.value().reading(), JsonConversion::Array);
        assert_eq!(
            json.value().value(),
            &ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new("{{ p }}")))
        );
    }

    #[test]
    fn a_vocab_property_lowers_to_the_identifier_its_transformation_names() {
        let declaration = single(
            r#"{ category: { type: "VocabProperty", source: "{{ c }}", transformation: "urn" } }"#,
            "category",
        );
        let AttributeDeclaration::VocabProperty(vocab) = declaration else {
            panic!("a VocabProperty");
        };

        assert!(matches!(
            vocab.value(),
            VocabPropertyValue::V4 {
                reading: IdentifierReading::Urn,
                ..
            }
        ));
    }

    #[test]
    fn a_language_property_lowers_to_its_language_map_entry_by_entry() {
        let declaration = single(
            r#"{ label: { type: "LanguageProperty", valueType: "langString", languageMap: { en: { source: "{{ en }}" }, sl: { source: "{{ sl }}" } } } }"#,
            "label",
        );
        let AttributeDeclaration::LanguageProperty(label) = declaration else {
            panic!("a LanguageProperty");
        };
        let LanguageValue::Map(entries) = label.value() else {
            panic!("one entry per language");
        };

        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries.values().next(),
            Some(&ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new("{{ en }}"))))
        );
        assert_eq!(label.value_type().as_ref().map(ValueType::as_str), Some("langString"));
    }

    #[test]
    fn a_unit_code_on_a_type_other_than_property_is_dropped_with_a_finding() {
        let (lowered, findings) = lowered(
            r#"{ location: { type: "GeoProperty", source: "{{ g }}", properties: { unitCode: { source: "MTR" }, observedAt: { source: "{{ ts }}" } } } }"#,
            "location",
            Relationships::Linked,
        );
        let declaration = lowered.unwrap().first().clone();

        assert_eq!(described(&findings), [without_effect("`location`", IneffectiveKey::UnitCode)]);
        assert_eq!(declaration.unit_code(), None);
        assert!(declaration.qualifiers().observed_at().is_some());
        assert!(declaration.sub_attributes().is_empty());
    }

    #[test]
    fn an_attribute_without_instances_lowers_to_one_declaration() {
        let (lowered, findings) = lowered(r#"{ name: { source: "{{ n }}" } }"#, "name", Relationships::Linked);

        assert!(matches!(lowered, Some(AttributeInstances::Single(_))));
        assert_eq!(findings, []);
    }

    #[test]
    fn instances_lower_to_one_declaration_each_with_their_own_properties_and_value_type() {
        let (lowered, findings) = lowered(
            r#"{
                forecast: {
                    transformation: "float",
                    valueType: "Number",
                    properties: { accuracy: { source: "{{ a }}" }, observedAt: { source: "{{ shared_time }}" } },
                    instances: [
                        { source: "{{ ecmwf }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:ecmwf" }, observedAt: { source: "{{ own_time }}" } } },
                        { source: "{{ gfs }}", valueType: "Measurement" },
                    ],
                },
            }"#,
            "forecast",
            Relationships::Linked,
        );
        let Some(AttributeInstances::Multiple(instances)) = lowered else {
            panic!("instances");
        };
        let [AttributeDeclaration::Property(first), AttributeDeclaration::Property(second)] = instances.as_slice() else {
            panic!("two Property instances");
        };

        assert_eq!(findings, []);
        assert_eq!(
            first.value().value(),
            &ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new("{{ ecmwf }}")))
        );
        assert_eq!(first.value().reading(), PropertyConversion::One(ValueReading::Float));
        assert_eq!(first.value_type().as_ref().map(ValueType::as_str), Some("Number"));
        assert_eq!(
            first.qualifiers().observed_at().as_ref().map(QualifierDeclaration::value),
            Some(&ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new("{{ own_time }}"))))
        );
        assert!(first.qualifiers().dataset_id().is_some());
        assert_eq!(first.sub_attributes().keys().map(NameBuf::as_str).collect::<Vec<_>>(), ["accuracy"]);
        assert_eq!(
            second.value().value(),
            &ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new("{{ gfs }}")))
        );
        assert_eq!(second.value_type().as_ref().map(ValueType::as_str), Some("Measurement"));
        assert_eq!(
            second.qualifiers().observed_at().as_ref().map(QualifierDeclaration::value),
            Some(&ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new(
                "{{ shared_time }}"
            ))))
        );
        assert_eq!(second.qualifiers().dataset_id(), &None);
    }

    #[test]
    fn a_relationship_instance_with_a_target_and_no_source_is_dropped_with_a_finding_naming_it() {
        let (lowered, findings) = lowered(
            r#"{
                refInstances: {
                    type: "Relationship",
                    target: { entity: "Building" },
                    instances: [
                        { source: "{{ b }}" },
                        { properties: { datasetId: { source: "urn:ngsi-ld:Dataset:former" } } },
                    ],
                },
            }"#,
            "refInstances",
            Relationships::Linked,
        );
        let Some(AttributeInstances::Multiple(instances)) = lowered else {
            panic!("instances");
        };

        assert_eq!(
            described(&findings),
            [without_effect("Instance 2 of `refInstances`", IneffectiveKey::RelationshipSource)]
        );
        assert_eq!(instances.len(), 1);
        assert_eq!(instances.first().kind(), NgsiLdAttributeKind::Relationship);
    }

    #[test]
    fn a_list_relationship_instance_with_a_target_and_no_source_is_dropped_with_a_finding_naming_it() {
        let (lowered, findings) = lowered(
            r#"{
                refCodes: {
                    type: "ListRelationship",
                    target: { entity: "Country" },
                    instances: [
                        { properties: { datasetId: { source: "urn:ngsi-ld:Dataset:former" } } },
                        { source: "{{ codes }}" },
                    ],
                },
            }"#,
            "refCodes",
            Relationships::Linked,
        );
        let Some(AttributeInstances::Multiple(instances)) = lowered else {
            panic!("instances");
        };

        assert_eq!(
            described(&findings),
            [without_effect("Instance 1 of `refCodes`", IneffectiveKey::RelationshipSource)]
        );
        assert!(matches!(instances.as_slice(), [AttributeDeclaration::ListRelationship(_)]));
    }

    #[test]
    fn an_attribute_whose_every_instance_is_dropped_lowers_to_nothing() {
        let (lowered, findings) = lowered(
            r#"{ refInstances: { type: "Relationship", target: { entity: "Building" }, instances: [{}, {}] } }"#,
            "refInstances",
            Relationships::Linked,
        );

        assert_eq!(lowered, None);
        assert_eq!(
            described(&findings),
            [
                without_effect("Instance 1 of `refInstances`", IneffectiveKey::RelationshipSource),
                without_effect("Instance 2 of `refInstances`", IneffectiveKey::RelationshipSource),
            ]
        );
    }

    #[test]
    fn the_instances_of_a_relationship_without_a_target_each_name_the_missing_target() {
        let (lowered, findings) = lowered(
            r#"{ refInstances: { type: "Relationship", instances: [{ source: "{{ a }}" }, { source: "{{ b }}" }] } }"#,
            "refInstances",
            Relationships::Linked,
        );

        assert_eq!(lowered, None);
        assert_eq!(
            described(&findings),
            [
                without_effect("`refInstances`", IneffectiveKey::RelationshipTarget),
                without_effect("`refInstances`", IneffectiveKey::RelationshipTarget),
            ]
        );
    }

    #[test]
    fn a_relationship_with_a_target_and_a_source_lowers_to_the_object_v4_builds_of_the_target_type() {
        let declaration = single(
            r#"{ refDevice: { type: "Relationship", source: "{{ d }}", target: { entity: "Device" } } }"#,
            "refDevice",
        );
        let AttributeDeclaration::Relationship(relationship) = declaration else {
            panic!("a Relationship");
        };

        assert_eq!(
            relationship.object().templates(),
            &[identifier("Device", vec1![TemplateSource::new("{{ d }}")])]
        );
        assert_eq!(relationship.object_type().as_ref().map(ToString::to_string).as_deref(), Some("Device"));
    }

    #[test]
    fn each_part_of_a_list_source_is_one_template_of_the_relationship_object() {
        let declaration = single(
            r#"{ refDevice: { type: "Relationship", source: ["{{ a }}", "-", "{{ b }}"], target: { entity: "Device" } } }"#,
            "refDevice",
        );
        let AttributeDeclaration::Relationship(relationship) = declaration else {
            panic!("a Relationship");
        };

        assert_eq!(
            relationship.object().templates(),
            &[identifier(
                "Device",
                vec1![TemplateSource::new("{{ a }}"), TemplateSource::new("-"), TemplateSource::new("{{ b }}")]
            )]
        );
    }

    #[test]
    fn a_list_relationship_lowers_to_one_object_per_token_of_its_source() {
        let declaration = single(
            r#"{ refCountries: { type: "ListRelationship", source: "{{ codes }}", target: { entity: "Country" } } }"#,
            "refCountries",
        );
        let AttributeDeclaration::ListRelationship(relationship) = declaration else {
            panic!("a ListRelationship");
        };

        assert_eq!(
            relationship.object_list(),
            &ObjectListDeclaration::Each {
                items: ItemSource::V4Tokens(vec1![TemplateSource::new("{{ codes }}")]),
                object: UriTemplate::new(
                    UriForm::Composite(vec1![
                        literal("urn:ngsi-ld:Country:"),
                        UriPart::Expression {
                            template: TemplateSource::new("{{ item | ascii_id }}"),
                            insertion: Insertion::Encoded,
                        },
                    ]),
                    TemplateNamespaces::Entities,
                ),
            }
        );
        assert_eq!(relationship.object_type().as_ref().map(ToString::to_string).as_deref(), Some("Country"));
    }

    #[test]
    fn a_relationship_keeps_its_qualifiers_and_sub_attributes_and_drops_a_unit_code() {
        let (lowered, findings) = lowered(
            r#"{
                link: {
                    type: "Relationship",
                    source: "{{ d }}",
                    target: { entity: "Device" },
                    properties: { datasetId: { source: "urn:ngsi-ld:Dataset:main" }, unitCode: { source: "MTR" }, note: { source: "{{ note }}" } },
                },
            }"#,
            "link",
            Relationships::Linked,
        );
        let declaration = lowered.unwrap().first().clone();

        assert_eq!(described(&findings), [without_effect("`link`", IneffectiveKey::UnitCode)]);
        assert!(declaration.qualifiers().dataset_id().is_some());
        assert_eq!(declaration.sub_attributes().keys().map(NameBuf::as_str).collect::<Vec<_>>(), ["note"]);
    }

    #[test]
    fn a_relationship_without_a_target_is_dropped_with_a_finding() {
        let (lowered, findings) = lowered(
            r#"{ refNothing: { type: "Relationship", source: "{{ n }}" } }"#,
            "refNothing",
            Relationships::Linked,
        );

        assert_eq!(lowered, None);
        assert_eq!(described(&findings), [without_effect("`refNothing`", IneffectiveKey::RelationshipTarget)]);
    }

    #[test]
    fn a_relationship_with_a_target_and_no_source_is_dropped_with_a_finding() {
        let (lowered, findings) = lowered(
            r#"{ refSourceless: { type: "Relationship", target: { entity: "Building" } } }"#,
            "refSourceless",
            Relationships::Linked,
        );

        assert_eq!(lowered, None);
        assert_eq!(described(&findings), [without_effect("`refSourceless`", IneffectiveKey::RelationshipSource)]);
    }

    #[test]
    fn the_instances_of_an_inert_relationship_are_dropped_without_a_finding_even_without_a_source() {
        let attributes = r#"{
            owner: {
                type: "Relationship",
                target: { entity: "Organization" },
                instances: [{ source: "{{ a }}" }, { properties: { datasetId: { source: "urn:ngsi-ld:Dataset:b" } } }],
            },
        }"#;

        let (inert, findings) = lowered(attributes, "owner", Relationships::Inert);

        assert_eq!(inert, None);
        assert_eq!(findings, []);
    }

    #[test]
    fn an_inert_relationship_is_dropped_without_a_finding() {
        let attributes = r#"{ owner: { type: "Relationship", source: "{{ o }}", target: { entity: "Organization" } } }"#;
        let (inert, inert_findings) = lowered(attributes, "owner", Relationships::Inert);
        let (linked, linked_findings) = lowered(attributes, "owner", Relationships::Linked);

        assert_eq!(inert, None);
        assert_eq!(inert_findings, []);
        assert!(linked.is_some());
        assert_eq!(linked_findings, []);
    }

    #[test]
    fn an_inert_list_relationship_without_a_target_is_dropped_without_a_finding() {
        let (lowered, findings) = lowered(r#"{ owners: { type: "ListRelationship", source: "{{ o }}" } }"#, "owners", Relationships::Inert);

        assert_eq!(lowered, None);
        assert_eq!(findings, []);
    }

    #[test]
    fn a_conversion_that_cannot_run_is_returned_as_the_error_loading_would_have_refused() {
        let attribute: Attribute = serde_json5::from_str(r#"{ type: "GeoProperty", source: "{{ g }}", transformation: "float" }"#).unwrap();
        let mut findings = Vec::new();
        let result =
            DeclarationLowering::new(DeclaringEntity::Main, Relationships::Linked, &mut findings).attribute(&NameBuf::new("location").unwrap(), &attribute);

        assert!(matches!(result, Err(MappingError::TransformationNotAdmitted { .. })));
        assert_eq!(findings, []);
    }
}
