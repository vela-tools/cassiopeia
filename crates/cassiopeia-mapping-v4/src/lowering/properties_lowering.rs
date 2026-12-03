use crate::{
    attribute::{Attribute, Attributes, instance::AttributeInstance},
    conversion_resolution::qualifier_reading,
    ignored_key::{IneffectiveKey, QualifierMember},
    lowering::{
        declaration_lowering::DeclarationLowering,
        value_lowering::{ValueInput, source_value},
    },
};
use cassiopeia_mapping::{
    declaration_site::Declaration,
    declaration_trail::{DeclarationTrail, Nesting},
    document::{
        attribute_declaration::SubAttributes,
        attribute_instances::AttributeInstances,
        dataset_id_declaration::DatasetIdDeclaration,
        qualifiers::{QualifierDeclaration, Qualifiers},
        template_form::Written,
    },
    error::Result,
};
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, attribute_qualifier::AttributeQualifier, name::NameBuf};
use indexmap::IndexMap;
use strum::IntoEnumIterator;

impl DeclarationLowering<'_> {
    /// Lowers the `properties` of the declaration `name` into its qualifiers, its `unitCode` when it
    /// keeps one, and its sub-attributes, in declaration order.
    pub(crate) fn qualified(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        properties: &IndexMap<&NameBuf, &Attribute>,
        unit_code: UnitCode,
    ) -> Result<QualifiedProperties> {
        let frame = DeclarationTrail::below(name, Nesting::SubAttribute, owners);
        let (mut dataset_id, mut observed_at, mut expires_at, mut kept_unit_code) = (None, None, None, None);
        let mut sub_attributes = SubAttributes::new();
        for (key, property) in properties {
            let qualifier = AttributeQualifier::iter().find(|qualifier| key.as_str() == <&str>::from(*qualifier));
            let slot = match qualifier {
                Some(AttributeQualifier::DatasetId) => &mut dataset_id,
                Some(AttributeQualifier::ObservedAt) => &mut observed_at,
                Some(AttributeQualifier::ExpiresAt) => &mut expires_at,
                Some(AttributeQualifier::UnitCode) => match unit_code {
                    UnitCode::Kept => &mut kept_unit_code,
                    UnitCode::Dropped => {
                        self.drop_construct(Declaration::Attribute(DeclarationTrail::path_of(owners, name)), IneffectiveKey::UnitCode);
                        continue;
                    }
                },
                None => {
                    let shared = shared_properties(property);
                    if let Some(declaration) = self.declaration(
                        Some(&frame),
                        key,
                        property,
                        ValueInput::Declared(property),
                        &shared,
                        property.value_type().as_ref(),
                    )? {
                        // The model owns its names, held apart from the document they are read from.
                        sub_attributes.insert((*key).clone(), AttributeInstances::Single(Box::new(declaration)));
                    }
                    continue;
                }
            };
            *slot = self.qualifier(&frame, key, property)?;
        }
        Ok(QualifiedProperties {
            qualifiers: Qualifiers::new(dataset_id.map(DatasetIdDeclaration::V4), observed_at, expires_at),
            unit_code: kept_unit_code,
            sub_attributes,
        })
    }

    /// Lowers the qualifier `key`, declared beneath `frame`: its `source` read as its
    /// `transformation` reads it, every key a qualifier does not take dropped, and the whole
    /// qualifier dropped when it declares no `source`.
    fn qualifier(&mut self, frame: &DeclarationTrail<'_>, key: &NameBuf, property: &Attribute) -> Result<Option<QualifierDeclaration<Written>>> {
        let site = || Declaration::Attribute(DeclarationTrail::path_of(Some(frame), key));
        let members = [
            (!matches!(property.kind(), NgsiLdAttributeKind::Property), QualifierMember::Type),
            (
                property.properties().as_ref().is_some_and(|properties| !properties.is_empty()),
                QualifierMember::Properties,
            ),
            (!property.mappings().is_empty(), QualifierMember::Mappings),
            (!property.language_map().is_empty(), QualifierMember::LanguageMap),
            (property.geometry().is_some(), QualifierMember::Geometry),
            (property.target().is_some(), QualifierMember::Target),
            (property.value_type().is_some(), QualifierMember::ValueType),
        ];
        for (declared, member) in members {
            if declared {
                self.drop_construct(site(), IneffectiveKey::QualifierMember(member));
            }
        }
        if property.source().is_none() {
            self.drop_construct(site(), IneffectiveKey::QualifierSource);
            return Ok(None);
        }

        let reading = qualifier_reading(key, property)?;
        Ok(Some(QualifierDeclaration::new(source_value(property.source().as_ref()), reading)))
    }
}

/// The `properties` of one declaration, lowered: its qualifiers, its `unitCode` when it keeps one,
/// and its sub-attributes.
pub(crate) struct QualifiedProperties {
    /// The `datasetId`, `observedAt` and `expiresAt`.
    pub(crate) qualifiers: Qualifiers<Written>,
    /// The `unitCode`, kept by a `Property` alone.
    pub(crate) unit_code: Option<QualifierDeclaration<Written>>,
    /// The sub-attributes, in declaration order.
    pub(crate) sub_attributes: SubAttributes<Written>,
}

/// Whether the declaration being lowered keeps a `unitCode`, which only a `Property` carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnitCode {
    /// A `Property`'s `unitCode` is kept.
    Kept,
    /// Any other type's `unitCode` is dropped.
    Dropped,
}

/// The `properties` an attribute declares, in order.
pub(crate) fn shared_properties(attribute: &Attribute) -> IndexMap<&NameBuf, &Attribute> {
    attribute.properties().iter().flat_map(Attributes::iter).collect()
}

/// The `properties` one instance of `attribute` carries: the attribute's, overlaid by the
/// instance's own, an own key replacing a shared one where it stands and a new one appended.
pub(crate) fn instance_properties<'a>(attribute: &'a Attribute, instance: &'a AttributeInstance) -> IndexMap<&'a NameBuf, &'a Attribute> {
    let mut properties = shared_properties(attribute);
    properties.extend(instance.properties().iter().flat_map(Attributes::iter));
    properties
}

#[cfg(test)]
mod tests {
    use crate::{
        attribute::Attribute,
        ignored_key::{IgnoredKey, IneffectiveKey, QualifierMember},
        lowering::{
            declaration_lowering::{DeclarationLowering, Relationships},
            lowering_fixture::{attribute, described, template, without_effect},
            properties_lowering::{QualifiedProperties, UnitCode, instance_properties, shared_properties},
        },
    };
    use cassiopeia_mapping::{
        conversion::{property_conversion::PropertyConversion, value_reading::ValueReading},
        declaration_site::DeclaringEntity,
        document::{
            attribute_declaration::AttributeDeclaration,
            attribute_instances::AttributeInstances,
            dataset_id_declaration::DatasetIdDeclaration,
            qualifiers::QualifierDeclaration,
            template_form::Written,
            value_declaration::ValueDeclaration,
        },
    };
    use cassiopeia_ngsi_ld::{entity::name::NameBuf, value::types::TemporalValueType};
    use indexmap::IndexMap;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    /// The v4 `datasetId` a qualifier declaration lowered to, which every v4 one is.
    fn v4_qualifier(dataset_id: &DatasetIdDeclaration<Written>) -> Option<&QualifierDeclaration<Written>> {
        match dataset_id {
            DatasetIdDeclaration::V4(qualifier) => Some(qualifier),
            DatasetIdDeclaration::Uri(_) | DatasetIdDeclaration::DefaultInstance | DatasetIdDeclaration::Each { .. } => None,
        }
    }

    /// The `properties` of `attribute`, lowered as those of the top-level attribute `temperature`.
    fn qualified(attribute: &Attribute, unit_code: UnitCode) -> (QualifiedProperties, Vec<IgnoredKey>) {
        let mut findings = Vec::new();
        let qualified = DeclarationLowering::new(DeclaringEntity::Main, Relationships::Linked, &mut findings)
            .qualified(None, &NameBuf::new("temperature").unwrap(), &shared_properties(attribute), unit_code)
            .unwrap();
        (qualified, findings)
    }

    /// The names of `properties`, in order.
    fn keys(properties: &IndexMap<&NameBuf, &Attribute>) -> Vec<String> {
        properties.keys().map(|key| key.as_str().to_owned()).collect()
    }

    /// The name and `source` of each of `properties`, in order.
    fn sources(properties: &IndexMap<&NameBuf, &Attribute>) -> Vec<(String, Option<JsonValue>)> {
        properties
            .iter()
            .map(|(key, property)| (key.as_str().to_owned(), property.source().clone()))
            .collect()
    }

    #[test]
    fn dataset_id_observed_at_and_expires_at_become_typed_qualifiers() {
        let attribute = attribute(
            r#"{
                properties: {
                    datasetId: { source: "urn:ngsi-ld:Dataset:main" },
                    observedAt: { source: "{{ ts }}", transformation: "datetime" },
                    expiresAt: { source: "{{ until }}" },
                },
            }"#,
        );
        let (qualified, findings) = qualified(&attribute, UnitCode::Kept);

        assert_eq!(findings, []);
        assert_eq!(
            qualified
                .qualifiers
                .dataset_id()
                .as_ref()
                .and_then(v4_qualifier)
                .map(QualifierDeclaration::value),
            Some(&template("urn:ngsi-ld:Dataset:main"))
        );
        assert_eq!(
            qualified
                .qualifiers
                .dataset_id()
                .as_ref()
                .and_then(v4_qualifier)
                .map(QualifierDeclaration::reading),
            Some(PropertyConversion::One(ValueReading::Text))
        );
        assert_eq!(
            qualified.qualifiers.observed_at().as_ref().map(QualifierDeclaration::value),
            Some(&template("{{ ts }}"))
        );
        assert_eq!(
            qualified.qualifiers.observed_at().as_ref().map(QualifierDeclaration::reading),
            Some(PropertyConversion::One(ValueReading::Temporal(TemporalValueType::DateTime)))
        );
        assert_eq!(
            qualified.qualifiers.expires_at().as_ref().map(QualifierDeclaration::value),
            Some(&template("{{ until }}"))
        );
        assert_eq!(qualified.unit_code, None);
        assert!(qualified.sub_attributes.is_empty());
    }

    #[test]
    fn a_unit_code_is_kept_when_the_declaration_is_a_property() {
        let attribute = attribute(r#"{ properties: { unitCode: { source: "CEL" } } }"#);
        let (qualified, findings) = qualified(&attribute, UnitCode::Kept);

        assert_eq!(findings, []);
        assert_eq!(qualified.unit_code.as_ref().map(QualifierDeclaration::value), Some(&template("CEL")));
        assert!(qualified.sub_attributes.is_empty());
    }

    #[test]
    fn a_unit_code_is_dropped_with_a_finding_when_the_declaration_is_not_a_property() {
        let attribute = attribute(r#"{ properties: { unitCode: { source: "CEL" }, observedAt: { source: "{{ ts }}" } } }"#);
        let (qualified, findings) = qualified(&attribute, UnitCode::Dropped);

        assert_eq!(described(&findings), [without_effect("`temperature`", IneffectiveKey::UnitCode)]);
        assert_eq!(qualified.unit_code, None);
        assert!(qualified.qualifiers.observed_at().is_some());
        assert!(qualified.sub_attributes.is_empty());
    }

    #[test]
    fn the_other_keys_become_sub_attributes_in_declaration_order() {
        let attribute = attribute(
            r#"{
                properties: {
                    accuracy: { source: "{{ a }}", properties: { observedAt: { source: "{{ a_ts }}" } } },
                    datasetId: { source: "urn:ngsi-ld:Dataset:main" },
                    confidence: { source: "{{ c }}", transformation: "float" },
                },
            }"#,
        );
        let (qualified, findings) = qualified(&attribute, UnitCode::Kept);
        let names: Vec<&str> = qualified.sub_attributes.keys().map(NameBuf::as_str).collect();
        let Some(AttributeDeclaration::Property(accuracy)) = qualified.sub_attributes.get("accuracy").map(AttributeInstances::first) else {
            panic!("a Property sub-attribute");
        };
        let Some(AttributeDeclaration::Property(confidence)) = qualified.sub_attributes.get("confidence").map(AttributeInstances::first) else {
            panic!("a Property sub-attribute");
        };

        assert_eq!(findings, []);
        assert_eq!(names, ["accuracy", "confidence"]);
        assert!(qualified.qualifiers.dataset_id().is_some());
        assert_eq!(accuracy.value().value(), &template("{{ a }}"));
        assert_eq!(
            accuracy.qualifiers().observed_at().as_ref().map(QualifierDeclaration::value),
            Some(&template("{{ a_ts }}"))
        );
        assert_eq!(confidence.value().reading(), PropertyConversion::One(ValueReading::Float));
    }

    #[test]
    fn a_sub_attribute_names_its_own_dropped_constructs_beneath_its_owner() {
        let attribute = attribute(
            r#"{
                properties: {
                    location: { type: "GeoProperty", source: "{{ g }}", properties: { unitCode: { source: "MTR" } } },
                    owner: { type: "Relationship", source: "{{ o }}" },
                },
            }"#,
        );
        let (qualified, findings) = qualified(&attribute, UnitCode::Kept);

        assert_eq!(
            described(&findings),
            [
                without_effect("`temperature.location`", IneffectiveKey::UnitCode),
                without_effect("`temperature.owner`", IneffectiveKey::RelationshipTarget),
            ]
        );
        assert_eq!(qualified.sub_attributes.keys().map(NameBuf::as_str).collect::<Vec<_>>(), ["location"]);
    }

    #[test]
    fn a_qualifier_is_read_from_its_source_alone() {
        let attribute = attribute(r#"{ properties: { observedAt: { source: ["{{ date }}", "T", "{{ time }}"], type: "Property" } } }"#);
        let (qualified, findings) = qualified(&attribute, UnitCode::Kept);

        assert_eq!(findings, []);
        assert!(matches!(
            qualified.qualifiers.observed_at().as_ref().map(QualifierDeclaration::value),
            Some(ValueDeclaration::Parts(parts)) if parts.len() == 3
        ));
    }

    #[test]
    fn each_member_a_qualifier_does_not_take_gives_one_finding_and_the_qualifier_keeps_its_source() {
        let attribute = attribute(
            r#"{
                properties: {
                    observedAt: {
                        type: "GeoProperty",
                        source: "{{ ts }}",
                        properties: { note: { source: "x" } },
                        mappings: { part: { source: "y" } },
                        languageMap: { en: { source: "z" } },
                        geometry: {},
                        target: { entity: "Device" },
                        valueType: "DateTime",
                    },
                },
            }"#,
        );
        let (qualified, findings) = qualified(&attribute, UnitCode::Kept);
        let site = "`temperature.observedAt`";

        assert_eq!(
            described(&findings),
            [
                without_effect(site, IneffectiveKey::QualifierMember(QualifierMember::Type)),
                without_effect(site, IneffectiveKey::QualifierMember(QualifierMember::Properties)),
                without_effect(site, IneffectiveKey::QualifierMember(QualifierMember::Mappings)),
                without_effect(site, IneffectiveKey::QualifierMember(QualifierMember::LanguageMap)),
                without_effect(site, IneffectiveKey::QualifierMember(QualifierMember::Geometry)),
                without_effect(site, IneffectiveKey::QualifierMember(QualifierMember::Target)),
                without_effect(site, IneffectiveKey::QualifierMember(QualifierMember::ValueType)),
            ]
        );
        assert_eq!(
            qualified.qualifiers.observed_at().as_ref().map(QualifierDeclaration::value),
            Some(&template("{{ ts }}"))
        );
        assert!(qualified.sub_attributes.is_empty());
    }

    #[test]
    fn a_qualifier_declaring_an_empty_properties_map_is_not_given_a_finding() {
        let attribute = attribute(r#"{ properties: { observedAt: { source: "{{ ts }}", properties: {} } } }"#);
        let (qualified, findings) = qualified(&attribute, UnitCode::Kept);

        assert_eq!(findings, []);
        assert!(qualified.qualifiers.observed_at().is_some());
    }

    #[test]
    fn a_qualifier_without_a_source_is_dropped_with_a_finding() {
        let attribute = attribute(r#"{ properties: { expiresAt: { transformation: "datetime" }, observedAt: { source: "{{ ts }}" } } }"#);
        let (qualified, findings) = qualified(&attribute, UnitCode::Kept);

        assert_eq!(
            described(&findings),
            [without_effect("`temperature.expiresAt`", IneffectiveKey::QualifierSource)]
        );
        assert_eq!(qualified.qualifiers.expires_at(), &None);
        assert!(qualified.qualifiers.observed_at().is_some());
    }

    #[test]
    fn a_qualifier_without_a_source_names_each_member_it_does_not_take_before_its_missing_source() {
        let attribute = attribute(r#"{ properties: { datasetId: { type: "VocabProperty", valueType: "String" } } }"#);
        let (qualified, findings) = qualified(&attribute, UnitCode::Kept);
        let site = "`temperature.datasetId`";

        assert_eq!(
            described(&findings),
            [
                without_effect(site, IneffectiveKey::QualifierMember(QualifierMember::Type)),
                without_effect(site, IneffectiveKey::QualifierMember(QualifierMember::ValueType)),
                without_effect(site, IneffectiveKey::QualifierSource),
            ]
        );
        assert_eq!(qualified.qualifiers.dataset_id(), &None);
    }

    #[test]
    fn an_attribute_without_properties_has_no_shared_properties() {
        let attribute = attribute(r#"{ source: "{{ t }}" }"#);

        assert_eq!(keys(&shared_properties(&attribute)), Vec::<String>::new());
    }

    #[test]
    fn the_shared_properties_are_the_attributes_properties_in_order() {
        let attribute = attribute(r#"{ properties: { b: { source: "1" }, a: { source: "2" }, c: { source: "3" } } }"#);

        assert_eq!(keys(&shared_properties(&attribute)), ["b", "a", "c"]);
    }

    #[test]
    fn an_instance_without_properties_carries_the_shared_ones() {
        let attribute = attribute(r#"{ properties: { a: { source: "1" } }, instances: [{ source: "{{ x }}" }] }"#);
        let instance = &attribute.instances().as_ref().unwrap()[0];

        assert_eq!(sources(&instance_properties(&attribute, instance)), [("a".to_owned(), Some(json!("1")))]);
    }

    #[test]
    fn an_instance_property_replaces_a_shared_one_where_it_stands_and_a_new_one_is_appended() {
        let attribute = attribute(
            r#"{
                properties: { a: { source: "shared a" }, b: { source: "shared b" }, c: { source: "shared c" } },
                instances: [{ properties: { d: { source: "own d" }, b: { source: "own b" } } }],
            }"#,
        );
        let instance = &attribute.instances().as_ref().unwrap()[0];

        assert_eq!(
            sources(&instance_properties(&attribute, instance)),
            [
                ("a".to_owned(), Some(json!("shared a"))),
                ("b".to_owned(), Some(json!("own b"))),
                ("c".to_owned(), Some(json!("shared c"))),
                ("d".to_owned(), Some(json!("own d"))),
            ]
        );
    }

    #[test]
    fn an_instance_of_an_attribute_without_shared_properties_carries_its_own() {
        let attribute = attribute(r#"{ instances: [{ properties: { datasetId: { source: "urn:ngsi-ld:Dataset:main" } } }] }"#);
        let instance = &attribute.instances().as_ref().unwrap()[0];

        assert_eq!(keys(&instance_properties(&attribute, instance)), ["datasetId"]);
    }
}
