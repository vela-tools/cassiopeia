use crate::{
    attribute::{Attribute, instance::AttributeInstance},
    conversion::Conversion,
    conversion_resolution::{conversion_of, shape_of},
    ignored_key::IneffectiveKey,
    lowering::declaration_lowering::DeclarationLowering,
};
use cassiopeia_mapping::{
    declaration_site::Declaration,
    declaration_trail::{DeclarationTrail, Nesting},
    document::{
        coordinate_reading::CoordinateReading,
        geo_property_declaration::GeoPropertyValue,
        json_property_declaration::JsonPropertyValue,
        language_property_declaration::{LanguageMapDeclaration, LanguageValue},
        list_property_declaration::ListPropertyValue,
        member_declaration::MemberDeclaration,
        property_declaration::PropertyValue,
        structured_value::StructuredValue,
        template_form::Written,
        value_declaration::ValueDeclaration,
        value_part::ValuePart,
        vocab_property_declaration::VocabPropertyValue,
    },
    error::{MappingError, Result},
    template::TemplateSource,
};
use cassiopeia_ngsi_ld::entity::{
    attribute::{NgsiLdAttributeKind, language_key::LanguageKey},
    name::NameBuf,
};
use indexmap::IndexMap;
use serde_json::Value as JsonValue;

impl DeclarationLowering<'_> {
    /// The value the declaration `name`, held beneath the declarations `owners` frames, reads from
    /// `input`: an attribute's nested `mappings` built member by member, or else its `source`; an
    /// instance's `source`.
    pub(crate) fn value(&mut self, owners: Option<&DeclarationTrail<'_>>, name: &NameBuf, input: ValueInput<'_>) -> Result<ValueDeclaration<Written>> {
        match input {
            ValueInput::Declared(attribute) if !attribute.mappings().is_empty() => Ok(ValueDeclaration::Members(self.members(owners, name, attribute)?)),
            ValueInput::Declared(_) | ValueInput::Instance(_) => Ok(source_value(input.source())),
        }
    }

    /// The `languageMap` the `LanguageProperty` `name` reads from `input`: its entries one language
    /// at a time when it declares them, and otherwise one value read whole as the map.
    pub(crate) fn language_value(&mut self, owners: Option<&DeclarationTrail<'_>>, name: &NameBuf, input: ValueInput<'_>) -> Result<LanguageValue<Written>> {
        match input {
            ValueInput::Declared(attribute) if !attribute.language_map().is_empty() => {
                let mut entries = LanguageMapDeclaration::new();
                for (language, entry) in attribute.language_map() {
                    if entry.properties().as_ref().is_some_and(|properties| !properties.is_empty()) {
                        self.drop_construct(
                            Declaration::LanguageEntry {
                                attribute: DeclarationTrail::path_of(owners, name),
                                // The finding owns its site, since it outlives the lowering that found it.
                                language: LanguageKey::Tag(language.clone()),
                            },
                            IneffectiveKey::ValueMemberProperties,
                        );
                    }
                    // The model owns its tags, held apart from the document they are read from.
                    entries.insert(LanguageKey::Tag(language.clone()), source_value(entry.source().as_ref()));
                }
                Ok(LanguageValue::Map(entries))
            }
            ValueInput::Declared(_) | ValueInput::Instance(_) => Ok(LanguageValue::Whole(self.value(owners, name, input)?)),
        }
    }

    /// The members the nested `mappings` of the declaration `name` build its value from, each read
    /// as the type it declares; a relationship, which is no value, is dropped.
    fn members(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        attribute: &Attribute,
    ) -> Result<IndexMap<NameBuf, MemberDeclaration<Written>>> {
        let frame = DeclarationTrail::below(name, Nesting::Member, owners);
        let mut members = IndexMap::new();
        for (key, member) in attribute.mappings() {
            let site = || Declaration::Attribute(DeclarationTrail::path_of(Some(&frame), key));
            let kind = *member.kind();
            if matches!(kind, NgsiLdAttributeKind::Relationship | NgsiLdAttributeKind::ListRelationship) {
                self.drop_construct(site(), IneffectiveKey::RelationshipMember);
                continue;
            }
            if member.properties().as_ref().is_some_and(|properties| !properties.is_empty()) {
                self.drop_construct(site(), IneffectiveKey::ValueMemberProperties);
            }
            let geometry = member.geometry().unwrap_or_default();
            let input = ValueInput::Declared(member);
            let declaration = match conversion_of(key, member, shape_of(member), kind)? {
                Conversion::Property(reading) => MemberDeclaration::Property(PropertyValue::new(self.value(Some(&frame), key, input)?, reading, geometry)),
                Conversion::GeoProperty(target) => MemberDeclaration::GeoProperty(GeoPropertyValue::new(
                    self.value(Some(&frame), key, input)?,
                    target,
                    geometry,
                    CoordinateReading::V4,
                )),
                Conversion::ListProperty(reading) => {
                    MemberDeclaration::ListProperty(ListPropertyValue::new(self.value(Some(&frame), key, input)?, reading, geometry))
                }
                Conversion::JsonProperty(reading) => MemberDeclaration::JsonProperty(JsonPropertyValue::new(self.value(Some(&frame), key, input)?, reading)),
                Conversion::VocabProperty(reading) => MemberDeclaration::VocabProperty(VocabPropertyValue::V4 {
                    value: self.value(Some(&frame), key, input)?,
                    reading,
                }),
                Conversion::LanguageProperty => MemberDeclaration::LanguageProperty(self.language_value(Some(&frame), key, input)?),
                Conversion::Relationship => {
                    self.drop_construct(site(), IneffectiveKey::RelationshipMember);
                    continue;
                }
                Conversion::LanguageText => {
                    return Err(MappingError::ShapeNotAdmitted {
                        // The finding owns its site, since it outlives the lowering that found it.
                        attribute: key.clone(),
                        kind,
                        shape: shape_of(member),
                    });
                }
            };
            // The model owns its names, held apart from the document they are read from.
            members.insert(key.clone(), declaration);
        }
        Ok(members)
    }
}

/// What one declaration of a v4 attribute reads its value from.
#[derive(Clone, Copy)]
pub(crate) enum ValueInput<'a> {
    /// What the attribute itself declares: its `languageMap`, else its `mappings`, else its
    /// `source`.
    Declared(&'a Attribute),
    /// The `source` of one of the attribute's instances, which every instance reads.
    Instance(&'a AttributeInstance),
}

impl<'a> ValueInput<'a> {
    /// The `source` the input reads.
    pub(crate) fn source(self) -> Option<&'a JsonValue> {
        match self {
            ValueInput::Declared(attribute) => attribute.source().as_ref(),
            ValueInput::Instance(instance) => instance.source().as_ref(),
        }
    }
}

/// The value a v4 `source` reads: one template, the parts of a list, a literal that is neither, or
/// nothing at all when none is declared.
pub(crate) fn source_value(source: Option<&JsonValue>) -> ValueDeclaration<Written> {
    match source {
        None => ValueDeclaration::Parts(Vec::new()),
        Some(JsonValue::String(text)) => ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new(text.as_str()))),
        Some(JsonValue::Array(parts)) => ValueDeclaration::Parts(
            parts
                .iter()
                .map(|part| match part {
                    JsonValue::String(text) => ValuePart::Template(TemplateSource::new(text.as_str())),
                    // The model owns the literal, held apart from the document it is read from.
                    other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_) | JsonValue::Object(_)) => {
                        ValuePart::Literal(other.clone())
                    }
                })
                .collect(),
        ),
        // The model owns the literal, held apart from the document it is read from.
        Some(other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Object(_))) => {
            ValueDeclaration::Structured(StructuredValue::Literal(other.clone()))
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        ignored_key::{IgnoredKey, IneffectiveKey},
        lowering::{
            declaration_lowering::{DeclarationLowering, Relationships},
            lowering_fixture::{attribute, described, template, without_effect},
            value_lowering::{ValueInput, source_value},
        },
    };
    use cassiopeia_geometry::{geometry::GeometryKind, policy::GeometryPolicy, strategy::Winding, target::GeometryTarget};
    use cassiopeia_mapping::{
        conversion::{
            json_conversion::JsonConversion,
            list_conversion::ListConversion,
            property_conversion::PropertyConversion,
            value_reading::{IdentifierReading, ValueReading},
        },
        declaration_site::DeclaringEntity,
        document::{
            language_property_declaration::LanguageValue,
            member_declaration::MemberDeclaration,
            structured_value::StructuredValue,
            template_form::Written,
            value_declaration::ValueDeclaration,
            value_part::ValuePart,
            vocab_property_declaration::VocabPropertyValue,
        },
        error::MappingError,
        template::TemplateSource,
    };
    use cassiopeia_ngsi_ld::entity::name::NameBuf;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    /// The value the top-level attribute `address` reads from `input`, with what lowering dropped.
    fn value_of(input: ValueInput<'_>) -> (Result<ValueDeclaration<Written>, MappingError>, Vec<IgnoredKey>) {
        let mut findings = Vec::new();
        let value = DeclarationLowering::new(DeclaringEntity::Main, Relationships::Linked, &mut findings).value(None, &NameBuf::new("address").unwrap(), input);
        (value, findings)
    }

    /// The `languageMap` the top-level attribute `label` reads from `input`, with what lowering dropped.
    fn language_value_of(input: ValueInput<'_>) -> (LanguageValue<Written>, Vec<IgnoredKey>) {
        let mut findings = Vec::new();
        let value = DeclarationLowering::new(DeclaringEntity::Main, Relationships::Linked, &mut findings)
            .language_value(None, &NameBuf::new("label").unwrap(), input)
            .unwrap();
        (value, findings)
    }

    #[test]
    fn an_absent_source_reads_no_parts() {
        assert_eq!(source_value(None), ValueDeclaration::Parts(Vec::new()));
    }

    #[test]
    fn a_text_source_reads_as_one_template() {
        assert_eq!(source_value(Some(&json!("{{ temperature }}"))), template("{{ temperature }}"));
    }

    #[test]
    fn a_list_source_reads_as_parts_each_text_one_a_template_and_each_other_one_a_literal() {
        let source = json!(["{{ street }}", " ", 7, true, null, { "k": 1 }, [1, 2]]);

        assert_eq!(
            source_value(Some(&source)),
            ValueDeclaration::Parts(vec![
                ValuePart::Template(TemplateSource::new("{{ street }}")),
                ValuePart::Template(TemplateSource::new(" ")),
                ValuePart::Literal(json!(7)),
                ValuePart::Literal(json!(true)),
                ValuePart::Literal(json!(null)),
                ValuePart::Literal(json!({ "k": 1 })),
                ValuePart::Literal(json!([1, 2])),
            ])
        );
    }

    #[test]
    fn an_empty_list_source_reads_no_parts() {
        assert_eq!(source_value(Some(&json!([]))), ValueDeclaration::Parts(Vec::new()));
    }

    #[test]
    fn a_source_that_is_not_text_or_a_list_reads_as_a_literal() {
        for literal in [json!(3.5), json!(false), json!({ "a": [1] }), json!(null)] {
            assert_eq!(
                source_value(Some(&literal)),
                ValueDeclaration::Structured(StructuredValue::Literal(literal.clone()))
            );
        }
    }

    #[test]
    fn an_input_reads_the_source_its_attribute_or_instance_declares() {
        let attribute = attribute(r#"{ source: "{{ a }}", instances: [{ source: ["{{ b }}"] }, {}] }"#);
        let instances = attribute.instances().as_ref().unwrap();

        assert_eq!(ValueInput::Declared(&attribute).source(), Some(&json!("{{ a }}")));
        assert_eq!(ValueInput::Instance(&instances[0]).source(), Some(&json!(["{{ b }}"])));
        assert_eq!(ValueInput::Instance(&instances[1]).source(), None);
    }

    #[test]
    fn an_attribute_without_a_source_declares_none_for_its_input() {
        let attribute = attribute(r#"{ mappings: { street: { source: "{{ street }}" } } }"#);

        assert_eq!(ValueInput::Declared(&attribute).source(), None);
    }

    #[test]
    fn a_declared_attribute_without_mappings_reads_its_source() {
        let attribute = attribute(r#"{ source: "{{ a }}" }"#);
        let (value, findings) = value_of(ValueInput::Declared(&attribute));

        assert_eq!(value.unwrap(), template("{{ a }}"));
        assert_eq!(findings, []);
    }

    #[test]
    fn a_declared_attribute_without_a_source_or_mappings_reads_no_parts() {
        let attribute = attribute("{}");
        let (value, _) = value_of(ValueInput::Declared(&attribute));

        assert_eq!(value.unwrap(), ValueDeclaration::Parts(Vec::new()));
    }

    #[test]
    fn an_instance_reads_its_own_source() {
        let attribute = attribute(r#"{ source: "{{ shared }}", instances: [{ source: ["{{ a }}", "{{ b }}"] }] }"#);
        let instance = &attribute.instances().as_ref().unwrap()[0];
        let (value, findings) = value_of(ValueInput::Instance(instance));

        assert_eq!(
            value.unwrap(),
            ValueDeclaration::Parts(vec![
                ValuePart::Template(TemplateSource::new("{{ a }}")),
                ValuePart::Template(TemplateSource::new("{{ b }}")),
            ])
        );
        assert_eq!(findings, []);
    }

    #[test]
    fn nested_mappings_read_member_by_member_each_as_the_type_it_declares() {
        let attribute = attribute(
            r#"{
                source: "{{ ignored }}",
                mappings: {
                    street: { source: "{{ street }}" },
                    level: { source: "{{ l }}", transformation: "float" },
                    geo: { type: "GeoProperty", source: "{{ g }}", transformation: "point", geometry: { winding: "keep" } },
                    tags: { type: "ListProperty", source: "{{ t }}" },
                    data: { type: "JsonProperty", source: "{{ d }}", transformation: "object" },
                    kind: { type: "VocabProperty", source: "{{ k }}", transformation: "urn" },
                    label: { type: "LanguageProperty", languageMap: { en: { source: "{{ en }}" } } },
                    inner: { mappings: { lat: { source: "{{ lat }}", transformation: "float" } } },
                },
            }"#,
        );
        let (value, findings) = value_of(ValueInput::Declared(&attribute));
        let ValueDeclaration::Members(members) = value.unwrap() else {
            panic!("members");
        };

        assert_eq!(findings, []);
        assert_eq!(
            members.keys().map(NameBuf::as_str).collect::<Vec<_>>(),
            ["street", "level", "geo", "tags", "data", "kind", "label", "inner"]
        );
        assert!(matches!(
            &members["street"],
            MemberDeclaration::Property(street) if street.value() == &template("{{ street }}") && street.reading() == PropertyConversion::One(ValueReading::Text)
        ));
        assert!(matches!(
            &members["level"],
            MemberDeclaration::Property(level) if level.reading() == PropertyConversion::One(ValueReading::Float)
        ));
        assert!(matches!(
            &members["geo"],
            MemberDeclaration::GeoProperty(geo)
                if geo.target() == GeometryTarget::Coerce(GeometryKind::Point)
                    && geo.geometry() == GeometryPolicy::builder().winding(Winding::Keep).build()
        ));
        assert!(matches!(
            &members["tags"],
            MemberDeclaration::ListProperty(tags) if tags.reading() == ListConversion::AsRead
        ));
        assert!(matches!(
            &members["data"],
            MemberDeclaration::JsonProperty(data) if data.reading() == JsonConversion::Object
        ));
        assert!(matches!(
            &members["kind"],
            MemberDeclaration::VocabProperty(VocabPropertyValue::V4 {
                reading: IdentifierReading::Urn,
                ..
            })
        ));
        assert!(matches!(
            &members["label"],
            MemberDeclaration::LanguageProperty(LanguageValue::Map(entries)) if entries.len() == 1
        ));
        let MemberDeclaration::Property(inner) = &members["inner"] else {
            panic!("a Property member");
        };
        assert_eq!(inner.reading(), PropertyConversion::One(ValueReading::Object));
        assert!(matches!(
            inner.value(),
            ValueDeclaration::Members(lat) if lat.keys().map(NameBuf::as_str).eq(["lat"])
        ));
    }

    #[test]
    fn a_relationship_member_is_dropped_with_a_finding_and_the_other_members_remain() {
        let attribute = attribute(
            r#"{
                mappings: {
                    owner: { type: "Relationship", source: "{{ o }}", target: { entity: "Person" } },
                    owners: { type: "ListRelationship", source: "{{ os }}" },
                    street: { source: "{{ street }}" },
                },
            }"#,
        );
        let (value, findings) = value_of(ValueInput::Declared(&attribute));
        let ValueDeclaration::Members(members) = value.unwrap() else {
            panic!("members");
        };

        assert_eq!(
            described(&findings),
            [
                without_effect("`address[owner]`", IneffectiveKey::RelationshipMember),
                without_effect("`address[owners]`", IneffectiveKey::RelationshipMember),
            ]
        );
        assert_eq!(members.keys().map(NameBuf::as_str).collect::<Vec<_>>(), ["street"]);
    }

    #[test]
    fn properties_on_a_member_are_dropped_with_a_finding_and_the_member_remains() {
        let attribute = attribute(r#"{ mappings: { street: { source: "{{ street }}", properties: { accuracy: { source: "1" } } } } }"#);
        let (value, findings) = value_of(ValueInput::Declared(&attribute));
        let ValueDeclaration::Members(members) = value.unwrap() else {
            panic!("members");
        };

        assert_eq!(
            described(&findings),
            [without_effect("`address[street]`", IneffectiveKey::ValueMemberProperties)]
        );
        assert!(matches!(&members["street"], MemberDeclaration::Property(street) if street.value() == &template("{{ street }}")));
    }

    #[test]
    fn an_empty_properties_map_on_a_member_is_not_given_a_finding() {
        let attribute = attribute(r#"{ mappings: { street: { source: "{{ street }}", properties: {} } } }"#);
        let (value, findings) = value_of(ValueInput::Declared(&attribute));

        assert!(value.is_ok());
        assert_eq!(findings, []);
    }

    #[test]
    fn a_member_whose_conversion_cannot_run_is_returned_as_the_error_loading_would_have_refused() {
        let attribute = attribute(r#"{ mappings: { bad: { type: "GeoProperty", source: "{{ g }}", transformation: "float" } } }"#);
        let (value, _) = value_of(ValueInput::Declared(&attribute));

        assert!(matches!(value, Err(MappingError::TransformationNotAdmitted { .. })));
    }

    #[test]
    fn a_language_map_reads_one_entry_per_language_in_order() {
        let attribute =
            attribute(r#"{ type: "LanguageProperty", source: "{{ ignored }}", languageMap: { sl: { source: "{{ sl }}" }, en: { source: ["{{ en }}"] } } }"#);
        let (value, findings) = language_value_of(ValueInput::Declared(&attribute));
        let LanguageValue::Map(entries) = value else {
            panic!("one entry per language");
        };

        assert_eq!(findings, []);
        assert_eq!(
            entries.iter().map(|(language, entry)| (language.as_str(), entry)).collect::<Vec<_>>(),
            [
                ("sl", &template("{{ sl }}")),
                ("en", &ValueDeclaration::Parts(vec![ValuePart::Template(TemplateSource::new("{{ en }}"))])),
            ]
        );
    }

    #[test]
    fn properties_on_a_language_entry_are_dropped_with_a_finding_and_the_entry_remains() {
        let attribute =
            attribute(r#"{ type: "LanguageProperty", languageMap: { en: { source: "{{ en }}", properties: { note: { source: "x" } } }, sl: {} } }"#);
        let (value, findings) = language_value_of(ValueInput::Declared(&attribute));
        let LanguageValue::Map(entries) = value else {
            panic!("one entry per language");
        };

        assert_eq!(
            described(&findings),
            [without_effect("The languageMap entry `en` of `label`", IneffectiveKey::ValueMemberProperties)]
        );
        assert_eq!(
            entries.iter().map(|(language, entry)| (language.as_str(), entry)).collect::<Vec<_>>(),
            [("en", &template("{{ en }}")), ("sl", &ValueDeclaration::Parts(Vec::new()))]
        );
    }

    #[test]
    fn a_language_property_without_a_language_map_reads_its_value_whole() {
        let attribute = attribute(r#"{ type: "LanguageProperty", source: "{{ names }}" }"#);
        let (value, findings) = language_value_of(ValueInput::Declared(&attribute));

        assert_eq!(value, LanguageValue::Whole(template("{{ names }}")));
        assert_eq!(findings, []);
    }

    #[test]
    fn a_language_property_instance_reads_its_own_source_whole() {
        let attribute = attribute(r#"{ type: "LanguageProperty", instances: [{ source: "{{ names }}" }] }"#);
        let instance = &attribute.instances().as_ref().unwrap()[0];
        let (value, _) = language_value_of(ValueInput::Instance(instance));

        assert_eq!(value, LanguageValue::Whole(template("{{ names }}")));
    }
}
