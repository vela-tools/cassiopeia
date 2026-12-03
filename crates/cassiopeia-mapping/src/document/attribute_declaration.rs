use crate::{
    conversion::{list_conversion::ListConversion, property_conversion::PropertyConversion},
    document::{
        attribute_instances::AttributeInstances,
        dataset_id_declaration::DatasetIdDeclaration,
        geo_property_declaration::GeoPropertyDeclaration,
        item_source::ItemSource,
        json_property_declaration::JsonPropertyDeclaration,
        language_property_declaration::LanguagePropertyDeclaration,
        list_property_declaration::ListPropertyDeclaration,
        list_relationship_declaration::ListRelationshipDeclaration,
        property_declaration::PropertyDeclaration,
        qualifiers::{QualifierDeclaration, Qualifiers},
        relationship_declaration::RelationshipDeclaration,
        template_form::TemplateForm,
        vocab_property_declaration::VocabPropertyDeclaration,
    },
};
use cassiopeia_ngsi_ld::{
    entity::{attribute::NgsiLdAttributeKind, entity_types::EntityTypes, name::NameBuf, value_type::ValueType},
    value::types::TemporalValueType,
};
use derive_where::derive_where;
use indexmap::IndexMap;

/// The sub-attributes of an attribute, keyed by name in declaration order, each an attribute of its
/// own, or the instances of one (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2 with 4.5.3, and Table
/// 5.2.5-1 note 1).
pub type SubAttributes<F> = IndexMap<NameBuf, AttributeInstances<F>>;

/// An attribute declaration of one NGSI-LD attribute type, holding only the members that type's
/// table lists.
#[derive_where(Debug, Clone, PartialEq)]
pub enum AttributeDeclaration<F: TemplateForm> {
    /// A `Property`.
    Property(PropertyDeclaration<F>),
    /// A `GeoProperty`.
    GeoProperty(GeoPropertyDeclaration<F>),
    /// A `LanguageProperty`.
    LanguageProperty(LanguagePropertyDeclaration<F>),
    /// A `VocabProperty`.
    VocabProperty(VocabPropertyDeclaration<F>),
    /// A `ListProperty`.
    ListProperty(ListPropertyDeclaration<F>),
    /// A `JsonProperty`.
    JsonProperty(JsonPropertyDeclaration<F>),
    /// A `Relationship`.
    Relationship(RelationshipDeclaration<F>),
    /// A `ListRelationship`.
    ListRelationship(ListRelationshipDeclaration<F>),
}

impl<F: TemplateForm> AttributeDeclaration<F> {
    /// The NGSI-LD attribute type this declaration builds.
    #[must_use]
    pub const fn kind(&self) -> NgsiLdAttributeKind {
        match self {
            AttributeDeclaration::Property(_) => NgsiLdAttributeKind::Property,
            AttributeDeclaration::GeoProperty(_) => NgsiLdAttributeKind::GeoProperty,
            AttributeDeclaration::LanguageProperty(_) => NgsiLdAttributeKind::LanguageProperty,
            AttributeDeclaration::VocabProperty(_) => NgsiLdAttributeKind::VocabProperty,
            AttributeDeclaration::ListProperty(_) => NgsiLdAttributeKind::ListProperty,
            AttributeDeclaration::JsonProperty(_) => NgsiLdAttributeKind::JsonProperty,
            AttributeDeclaration::Relationship(_) => NgsiLdAttributeKind::Relationship,
            AttributeDeclaration::ListRelationship(_) => NgsiLdAttributeKind::ListRelationship,
        }
    }

    /// The `datasetId`, `observedAt` and `expiresAt` this declaration carries.
    #[must_use]
    pub fn qualifiers(&self) -> &Qualifiers<F> {
        match self {
            AttributeDeclaration::Property(declaration) => declaration.qualifiers(),
            AttributeDeclaration::GeoProperty(declaration) => declaration.qualifiers(),
            AttributeDeclaration::LanguageProperty(declaration) => declaration.qualifiers(),
            AttributeDeclaration::VocabProperty(declaration) => declaration.qualifiers(),
            AttributeDeclaration::ListProperty(declaration) => declaration.qualifiers(),
            AttributeDeclaration::JsonProperty(declaration) => declaration.qualifiers(),
            AttributeDeclaration::Relationship(declaration) => declaration.qualifiers(),
            AttributeDeclaration::ListRelationship(declaration) => declaration.qualifiers(),
        }
    }

    /// The `unitCode` qualifier of a `Property`'s value, or `None` for every other type, which
    /// has no unit (ETSI GS CIM 009 v1.9.1 clause 4.5.2).
    #[must_use]
    pub fn unit_code(&self) -> Option<&QualifierDeclaration<F>> {
        match self {
            AttributeDeclaration::Property(declaration) => declaration.unit_code().as_ref(),
            AttributeDeclaration::GeoProperty(_)
            | AttributeDeclaration::LanguageProperty(_)
            | AttributeDeclaration::VocabProperty(_)
            | AttributeDeclaration::ListProperty(_)
            | AttributeDeclaration::JsonProperty(_)
            | AttributeDeclaration::Relationship(_)
            | AttributeDeclaration::ListRelationship(_) => None,
        }
    }

    /// The sub-attributes this declaration carries.
    #[must_use]
    pub fn sub_attributes(&self) -> &SubAttributes<F> {
        match self {
            AttributeDeclaration::Property(declaration) => declaration.sub_attributes(),
            AttributeDeclaration::GeoProperty(declaration) => declaration.sub_attributes(),
            AttributeDeclaration::LanguageProperty(declaration) => declaration.sub_attributes(),
            AttributeDeclaration::VocabProperty(declaration) => declaration.sub_attributes(),
            AttributeDeclaration::ListProperty(declaration) => declaration.sub_attributes(),
            AttributeDeclaration::JsonProperty(declaration) => declaration.sub_attributes(),
            AttributeDeclaration::Relationship(declaration) => declaration.sub_attributes(),
            AttributeDeclaration::ListRelationship(declaration) => declaration.sub_attributes(),
        }
    }

    /// The `valueType` this declaration writes, or `None` for a relationship, which has none.
    #[must_use]
    pub fn value_type(&self) -> Option<&ValueType> {
        match self {
            AttributeDeclaration::Property(declaration) => declaration.value_type().as_ref(),
            AttributeDeclaration::GeoProperty(declaration) => declaration.value_type().as_ref(),
            AttributeDeclaration::LanguageProperty(declaration) => declaration.value_type().as_ref(),
            AttributeDeclaration::VocabProperty(declaration) => declaration.value_type().as_ref(),
            AttributeDeclaration::ListProperty(declaration) => declaration.value_type().as_ref(),
            AttributeDeclaration::JsonProperty(declaration) => declaration.value_type().as_ref(),
            AttributeDeclaration::Relationship(_) | AttributeDeclaration::ListRelationship(_) => None,
        }
    }

    /// The time value data type this declaration reads a `Property`'s value, or each item of a
    /// `ListProperty`, as, or `None` when it reads no time.
    ///
    /// Only such a reading guarantees the form ETSI GS CIM 009 v1.9.1 clause 4.6.3 gives a
    /// `DateTime`, `Date` or `Time`, which a declared `valueType` naming one has to agree with.
    #[must_use]
    pub fn temporal_reading(&self) -> Option<TemporalValueType> {
        match self {
            AttributeDeclaration::Property(declaration) => match declaration.value().reading() {
                PropertyConversion::One(reading) => reading.temporal_type(),
                PropertyConversion::Array => None,
            },
            AttributeDeclaration::ListProperty(declaration) => match declaration.value().reading() {
                ListConversion::Each(reading) => reading.temporal_type(),
                ListConversion::AsRead => None,
            },
            AttributeDeclaration::GeoProperty(_)
            | AttributeDeclaration::LanguageProperty(_)
            | AttributeDeclaration::VocabProperty(_)
            | AttributeDeclaration::JsonProperty(_)
            | AttributeDeclaration::Relationship(_)
            | AttributeDeclaration::ListRelationship(_) => None,
        }
    }

    /// The types of the entities the objects of a `Relationship` or `ListRelationship` declaration
    /// are, or `None` for a relationship declaring none and for every other type, whose value is no
    /// entity reference (ETSI GS CIM 009 v1.9.1 clauses 4.5.3 and 4.5.22).
    #[must_use]
    pub fn object_type(&self) -> Option<&EntityTypes> {
        match self {
            AttributeDeclaration::Relationship(declaration) => declaration.object_type().as_ref(),
            AttributeDeclaration::ListRelationship(declaration) => declaration.object_type().as_ref(),
            AttributeDeclaration::Property(_)
            | AttributeDeclaration::GeoProperty(_)
            | AttributeDeclaration::LanguageProperty(_)
            | AttributeDeclaration::VocabProperty(_)
            | AttributeDeclaration::ListProperty(_)
            | AttributeDeclaration::JsonProperty(_) => None,
        }
    }

    /// Whether this declaration, or any sub-attribute beneath it, is a relationship carried as a
    /// sub-attribute: a nested relationship (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2 with 4.5.3).
    #[must_use]
    pub fn declares_nested_relationship(&self) -> bool {
        self.sub_attributes()
            .values()
            .flat_map(AttributeInstances::declarations)
            .any(|sub| matches!(sub, AttributeDeclaration::Relationship(_) | AttributeDeclaration::ListRelationship(_)) || sub.declares_nested_relationship())
    }

    /// Whether the instances this top-level declaration gives are told apart by the `datasetId`
    /// each record renders rather than by the declaration (ETSI GS CIM 009 v1.9.1 clause 4.5.5): one
    /// ranked by it (see [`AttributeDeclaration::is_ranked_by_dataset_id`]), or one giving an
    /// instance per item of its `each`, which only the `datasetId` each item renders tells apart.
    ///
    /// Clause 4.5.5 identifies the instances of a Property, a Relationship and every other attribute
    /// type alike by the entity, the attribute name and the `datasetId`, so a relationship is keyed
    /// as a Property is: each dataset its records name is one instance, holding the objects of the
    /// record kept for it. A mapping format v4 `datasetId` is read as text, never as a template, so no
    /// v4 declaration is keyed by it.
    #[must_use]
    pub fn is_keyed_by_dataset_id(&self) -> bool {
        self.each().is_some() || self.is_ranked_by_dataset_id()
    }

    /// Whether a current-state store ranks every instance this top-level declaration's records name
    /// on its own (ETSI GS CIM 009 v1.9.1 clause 4.5.5.3): a declaration with an `observedAt` of its
    /// own whose `datasetId` is a URI template that is not literal, rendered for each record or for
    /// each item of its `each`.
    #[must_use]
    pub fn is_ranked_by_dataset_id(&self) -> bool {
        let rendered = match self.qualifiers().dataset_id() {
            Some(DatasetIdDeclaration::Uri(template)) => !F::is_literal_uri(template),
            Some(DatasetIdDeclaration::Each { .. }) => true,
            Some(DatasetIdDeclaration::DefaultInstance | DatasetIdDeclaration::V4(_)) | None => false,
        };
        rendered && self.qualifiers().observed_at().is_some()
    }

    /// What the items of this declaration's `each` are read from, when it gives one instance per
    /// item of a list.
    #[must_use]
    pub fn each(&self) -> Option<&ItemSource<F>> {
        self.qualifiers().dataset_id().as_ref().and_then(DatasetIdDeclaration::items)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        compilation_fixture::{name, uri_template},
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
            json_property_declaration::{JsonPropertyDeclaration, JsonPropertyValue},
            language_map_reading::LanguageMapReading,
            language_property_declaration::{LanguagePropertyDeclaration, LanguageValue},
            list_property_declaration::{ListPropertyDeclaration, ListPropertyValue},
            list_relationship_declaration::ListRelationshipDeclaration,
            object_list_declaration::ObjectListDeclaration,
            property_declaration::{PropertyDeclaration, PropertyValue},
            qualifiers::{QualifierDeclaration, Qualifiers},
            relationship_declaration::RelationshipDeclaration,
            relationship_objects::RelationshipObjects,
            structured_value::StructuredValue,
            template_form::Written,
            value_declaration::ValueDeclaration,
            vocab_property_declaration::{VocabPropertyDeclaration, VocabPropertyValue},
        },
        template::{
            TemplateSource,
            template_namespaces::TemplateNamespaces,
            uri::uri_template::{UriForm, UriTemplate},
        },
    };
    use cassiopeia_geometry::{policy::GeometryPolicy, target::GeometryTarget};
    use cassiopeia_ngsi_ld::{
        entity::{attribute::NgsiLdAttributeKind, entity_types::EntityTypes, name::NameBuf, value_type::ValueType},
        value::types::TemporalValueType,
    };
    use pretty_assertions::assert_eq;
    use strum::IntoEnumIterator;

    fn value() -> ValueDeclaration<Written> {
        ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new("{{ v }}")))
    }

    fn object() -> UriTemplate {
        UriTemplate::new(UriForm::Whole(TemplateSource::new("{{ owner }}")), TemplateNamespaces::Entities)
    }

    fn unit() -> QualifierDeclaration<Written> {
        QualifierDeclaration::new(
            ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new("CEL"))),
            PropertyConversion::One(ValueReading::Text),
        )
    }

    fn property_value(reading: PropertyConversion) -> PropertyValue<Written> {
        PropertyValue::new(value(), reading, GeometryPolicy::default())
    }

    fn list_value(reading: ListConversion) -> ListPropertyValue<Written> {
        ListPropertyValue::new(value(), reading, GeometryPolicy::default())
    }

    /// A declaration of `kind` carrying `qualifiers`, `sub_attributes` and, unless `kind` is a
    /// relationship, which has no `valueType`, `value_type`.
    fn of_kind(
        kind: NgsiLdAttributeKind,
        qualifiers: Qualifiers<Written>,
        sub_attributes: SubAttributes<Written>,
        value_type: Option<ValueType>,
    ) -> AttributeDeclaration<Written> {
        match kind {
            NgsiLdAttributeKind::Property => AttributeDeclaration::Property(
                PropertyDeclaration::builder()
                    .value(property_value(PropertyConversion::One(ValueReading::Text)))
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            NgsiLdAttributeKind::GeoProperty => AttributeDeclaration::GeoProperty(
                GeoPropertyDeclaration::builder()
                    .value(GeoPropertyValue::new(
                        value(),
                        GeometryTarget::Preserve,
                        GeometryPolicy::default(),
                        CoordinateReading::V4,
                    ))
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            NgsiLdAttributeKind::LanguageProperty => AttributeDeclaration::LanguageProperty(
                LanguagePropertyDeclaration::builder()
                    .reading(LanguageMapReading::V4)
                    .value(LanguageValue::Whole(value()))
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            NgsiLdAttributeKind::VocabProperty => AttributeDeclaration::VocabProperty(
                VocabPropertyDeclaration::builder()
                    .value(VocabPropertyValue::V4 {
                        value: value(),
                        reading: IdentifierReading::Iri,
                    })
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            NgsiLdAttributeKind::ListProperty => AttributeDeclaration::ListProperty(
                ListPropertyDeclaration::builder()
                    .value(list_value(ListConversion::AsRead))
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            NgsiLdAttributeKind::JsonProperty => AttributeDeclaration::JsonProperty(
                JsonPropertyDeclaration::builder()
                    .value(JsonPropertyValue::new(value(), JsonConversion::Json))
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            NgsiLdAttributeKind::Relationship => AttributeDeclaration::Relationship(
                RelationshipDeclaration::builder()
                    .object(RelationshipObjects::One(object()))
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            NgsiLdAttributeKind::ListRelationship => AttributeDeclaration::ListRelationship(
                ListRelationshipDeclaration::builder()
                    .object_list(ObjectListDeclaration::Template(object()))
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
        }
    }

    /// A declaration of `kind` with no qualifier, no sub-attribute and no `valueType`.
    fn plain(kind: NgsiLdAttributeKind) -> AttributeDeclaration<Written> {
        of_kind(kind, Qualifiers::default(), SubAttributes::default(), None)
    }

    /// A declaration of `kind` whose only sub-attribute is `sub`.
    fn holding(kind: NgsiLdAttributeKind, sub: AttributeDeclaration<Written>) -> AttributeDeclaration<Written> {
        of_kind(
            kind,
            Qualifiers::default(),
            SubAttributes::from_iter([(name("nested"), AttributeInstances::Single(Box::new(sub)))]),
            None,
        )
    }

    fn property_reading(reading: PropertyConversion) -> AttributeDeclaration<Written> {
        AttributeDeclaration::Property(PropertyDeclaration::builder().value(property_value(reading)).build())
    }

    fn list_property_reading(reading: ListConversion) -> AttributeDeclaration<Written> {
        AttributeDeclaration::ListProperty(ListPropertyDeclaration::builder().value(list_value(reading)).build())
    }

    #[test]
    fn each_variant_reports_the_attribute_kind_it_builds() {
        for kind in NgsiLdAttributeKind::iter() {
            assert_eq!(plain(kind).kind(), kind, "{kind}");
        }
    }

    #[test]
    fn only_a_property_type_reports_the_value_type_it_declares() {
        let datatype = ValueType::new("xsd:string").unwrap();

        for kind in NgsiLdAttributeKind::iter() {
            let declaration = of_kind(kind, Qualifiers::default(), SubAttributes::default(), Some(datatype.clone()));
            let expected = match kind {
                NgsiLdAttributeKind::Property
                | NgsiLdAttributeKind::GeoProperty
                | NgsiLdAttributeKind::LanguageProperty
                | NgsiLdAttributeKind::VocabProperty
                | NgsiLdAttributeKind::ListProperty
                | NgsiLdAttributeKind::JsonProperty => Some(&datatype),
                NgsiLdAttributeKind::Relationship | NgsiLdAttributeKind::ListRelationship => None,
            };

            assert_eq!(declaration.value_type(), expected, "{kind}");
        }
    }

    #[test]
    fn a_property_type_declaring_no_value_type_reports_none() {
        for kind in NgsiLdAttributeKind::iter() {
            assert_eq!(plain(kind).value_type(), None, "{kind}");
        }
    }

    #[test]
    fn a_property_reports_its_unit_code() {
        let with_unit = AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(property_value(PropertyConversion::One(ValueReading::Float)))
                .unit_code(Some(unit()))
                .build(),
        );

        assert_eq!(with_unit.unit_code(), Some(&unit()));
    }

    #[test]
    fn a_property_declaring_no_unit_code_reports_none() {
        assert_eq!(plain(NgsiLdAttributeKind::Property).unit_code(), None);
    }

    #[test]
    fn no_attribute_type_but_a_property_has_a_unit_code() {
        for kind in NgsiLdAttributeKind::iter().filter(|kind| *kind != NgsiLdAttributeKind::Property) {
            assert_eq!(plain(kind).unit_code(), None, "{kind}");
        }
    }

    #[test]
    fn every_attribute_type_reports_the_qualifiers_it_declares() {
        let qualifiers = Qualifiers::new(Some(DatasetIdDeclaration::V4(unit())), None, Some(unit()));

        for kind in NgsiLdAttributeKind::iter() {
            let declaration = of_kind(kind, qualifiers.clone(), SubAttributes::default(), None);

            assert_eq!(declaration.qualifiers(), &qualifiers, "{kind}");
        }
    }

    #[test]
    fn every_attribute_type_reports_the_sub_attributes_it_declares_in_order() {
        for kind in NgsiLdAttributeKind::iter() {
            let sub_attributes = SubAttributes::from_iter([
                (name("accuracy"), AttributeInstances::Single(Box::new(plain(NgsiLdAttributeKind::Property)))),
                (name("source"), AttributeInstances::Single(Box::new(plain(NgsiLdAttributeKind::Relationship)))),
            ]);
            let declaration = of_kind(kind, Qualifiers::default(), sub_attributes, None);

            assert_eq!(
                declaration.sub_attributes().keys().map(NameBuf::to_string).collect::<Vec<_>>(),
                vec!["accuracy".to_owned(), "source".to_owned()],
                "{kind}"
            );
        }
    }

    #[test]
    fn a_property_read_as_one_time_value_reports_that_time_type() {
        for temporal in [TemporalValueType::DateTime, TemporalValueType::Date, TemporalValueType::Time] {
            let declaration = property_reading(PropertyConversion::One(ValueReading::Temporal(temporal)));

            assert_eq!(declaration.temporal_reading(), Some(temporal), "{temporal:?}");
        }
    }

    #[test]
    fn a_property_read_as_anything_but_a_time_reports_no_temporal_reading() {
        for reading in [
            PropertyConversion::One(ValueReading::Text),
            PropertyConversion::One(ValueReading::Integer),
            PropertyConversion::One(ValueReading::Json),
            PropertyConversion::Array,
        ] {
            assert_eq!(property_reading(reading).temporal_reading(), None, "{reading:?}");
        }
    }

    #[test]
    fn a_list_property_reading_each_item_as_a_time_reports_that_time_type() {
        for temporal in [TemporalValueType::DateTime, TemporalValueType::Date, TemporalValueType::Time] {
            let declaration = list_property_reading(ListConversion::Each(ValueReading::Temporal(temporal)));

            assert_eq!(declaration.temporal_reading(), Some(temporal), "{temporal:?}");
        }
    }

    #[test]
    fn a_list_property_keeping_its_items_or_reading_them_as_no_time_reports_no_temporal_reading() {
        assert_eq!(list_property_reading(ListConversion::AsRead).temporal_reading(), None);
        assert_eq!(list_property_reading(ListConversion::Each(ValueReading::Integer)).temporal_reading(), None);
    }

    #[test]
    fn an_attribute_type_other_than_property_and_list_property_reports_no_temporal_reading() {
        for kind in NgsiLdAttributeKind::iter().filter(|kind| !matches!(kind, NgsiLdAttributeKind::Property | NgsiLdAttributeKind::ListProperty)) {
            assert_eq!(plain(kind).temporal_reading(), None, "{kind}");
        }
    }

    #[test]
    fn a_declaration_without_sub_attributes_declares_no_nested_relationship() {
        for kind in NgsiLdAttributeKind::iter() {
            assert!(!plain(kind).declares_nested_relationship(), "{kind}");
        }
    }

    #[test]
    fn a_relationship_sub_attribute_at_depth_one_is_a_nested_relationship() {
        for holder in NgsiLdAttributeKind::iter() {
            for relationship in [NgsiLdAttributeKind::Relationship, NgsiLdAttributeKind::ListRelationship] {
                assert!(
                    holding(holder, plain(relationship)).declares_nested_relationship(),
                    "{holder} holding {relationship}"
                );
            }
        }
    }

    #[test]
    fn a_relationship_sub_attribute_at_depth_two_is_a_nested_relationship() {
        let inner = holding(NgsiLdAttributeKind::Property, plain(NgsiLdAttributeKind::Relationship));

        assert!(holding(NgsiLdAttributeKind::Property, inner).declares_nested_relationship());
    }

    #[test]
    fn a_relationship_holding_a_relationship_sub_attribute_declares_a_nested_relationship() {
        assert!(holding(NgsiLdAttributeKind::Relationship, plain(NgsiLdAttributeKind::Relationship)).declares_nested_relationship());
    }

    #[test]
    fn a_top_level_relationship_holding_only_property_sub_attributes_declares_no_nested_relationship() {
        for relationship in [NgsiLdAttributeKind::Relationship, NgsiLdAttributeKind::ListRelationship] {
            assert!(
                !holding(relationship, plain(NgsiLdAttributeKind::Property)).declares_nested_relationship(),
                "{relationship}"
            );
        }
    }

    #[test]
    fn property_sub_attributes_at_any_depth_declare_no_nested_relationship() {
        for sub in NgsiLdAttributeKind::iter().filter(|kind| !matches!(kind, NgsiLdAttributeKind::Relationship | NgsiLdAttributeKind::ListRelationship)) {
            let inner = holding(NgsiLdAttributeKind::Property, plain(sub));

            assert!(!holding(NgsiLdAttributeKind::Property, plain(sub)).declares_nested_relationship(), "{sub}");
            assert!(
                !holding(NgsiLdAttributeKind::GeoProperty, inner).declares_nested_relationship(),
                "{sub} at depth two"
            );
        }
    }

    #[test]
    fn a_relationship_among_several_sub_attributes_is_found() {
        let sub_attributes = SubAttributes::from_iter([
            (name("accuracy"), AttributeInstances::Single(Box::new(plain(NgsiLdAttributeKind::Property)))),
            (
                name("source"),
                AttributeInstances::Single(Box::new(plain(NgsiLdAttributeKind::ListRelationship))),
            ),
        ]);

        assert!(of_kind(NgsiLdAttributeKind::Property, Qualifiers::default(), sub_attributes, None).declares_nested_relationship());
    }

    /// The qualifiers of a declaration observed at `{{ time }}` whose `datasetId` is `dataset`.
    fn observed_in(dataset: Option<DatasetIdDeclaration<Written>>) -> Qualifiers<Written> {
        let observed_at = QualifierDeclaration::new(
            ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new("{{ time }}"))),
            PropertyConversion::One(ValueReading::Text),
        );
        Qualifiers::new(dataset, Some(observed_at), None)
    }

    fn templated() -> DatasetIdDeclaration<Written> {
        DatasetIdDeclaration::Uri(uri_template("urn:ngsi-ld:Dataset:{{ model }}"))
    }

    fn keyed(kind: NgsiLdAttributeKind, qualifiers: Qualifiers<Written>) -> bool {
        of_kind(kind, qualifiers, SubAttributes::default(), None).is_keyed_by_dataset_id()
    }

    #[test]
    fn every_attribute_type_observed_with_a_templated_dataset_id_is_keyed_by_it_a_relationship_and_a_list_relationship_included() {
        for kind in NgsiLdAttributeKind::iter() {
            assert!(keyed(kind, observed_in(Some(templated()))), "{kind}");
        }
    }

    #[test]
    fn a_declaration_without_an_observed_at_is_not_keyed_by_its_dataset_id() {
        for kind in NgsiLdAttributeKind::iter() {
            assert!(!keyed(kind, Qualifiers::new(Some(templated()), None, None)), "{kind}");
        }
    }

    #[test]
    fn a_declaration_whose_dataset_id_is_literal_is_not_keyed_by_it() {
        let literal = Some(DatasetIdDeclaration::Uri(uri_template("urn:ngsi-ld:Dataset:gfs")));
        for kind in NgsiLdAttributeKind::iter() {
            assert!(!keyed(kind, observed_in(literal.clone())), "{kind}");
        }
    }

    #[test]
    fn a_declaration_naming_the_default_instance_or_no_dataset_is_not_keyed_by_its_dataset_id() {
        for kind in NgsiLdAttributeKind::iter() {
            assert!(!keyed(kind, observed_in(Some(DatasetIdDeclaration::DefaultInstance))), "{kind}");
            assert!(!keyed(kind, observed_in(None)), "{kind}");
        }
    }

    #[test]
    fn a_mapping_format_v4_dataset_id_never_keys_a_declaration() {
        for kind in NgsiLdAttributeKind::iter() {
            assert!(!keyed(kind, observed_in(Some(DatasetIdDeclaration::V4(unit())))), "{kind}");
        }
    }

    #[test]
    fn only_a_relationship_type_reports_the_object_types_it_declares() {
        let types = EntityTypes::from(name("Device"));
        let relationship: AttributeDeclaration<Written> = AttributeDeclaration::Relationship(
            RelationshipDeclaration::builder()
                .object(RelationshipObjects::One(object()))
                .object_type(Some(types.clone()))
                .build(),
        );
        let list: AttributeDeclaration<Written> = AttributeDeclaration::ListRelationship(
            ListRelationshipDeclaration::builder()
                .object_list(ObjectListDeclaration::Template(object()))
                .object_type(Some(types.clone()))
                .build(),
        );

        assert_eq!(relationship.object_type(), Some(&types));
        assert_eq!(list.object_type(), Some(&types));
        for kind in NgsiLdAttributeKind::iter() {
            assert_eq!(plain(kind).object_type(), None, "{kind}");
        }
    }
}
