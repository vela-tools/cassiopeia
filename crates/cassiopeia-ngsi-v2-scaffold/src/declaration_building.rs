use crate::{
    attribute_reading::{Decision, PropertyReading},
    error::ScaffoldError,
    identifier_shape::object,
    percent_decoding::PercentDecoding,
    record_reference::{ReadMember, RecordReference},
    relationship_target::{KnownTarget, ObjectForm},
};
use cassiopeia_geometry::{policy::GeometryPolicy, target::GeometryTarget};
use cassiopeia_mapping::{
    conversion::{json_conversion::JsonConversion, list_conversion::ListConversion, property_conversion::PropertyConversion, value_reading::ValueReading},
    document::{
        attribute_declaration::{AttributeDeclaration, SubAttributes},
        coordinate_reading::CoordinateReading,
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
        vocab_template::VocabTemplate,
    },
    template::{TemplateSource, template_namespaces::TemplateNamespaces, uri::uri_template::UriTemplate},
};
use cassiopeia_ngsi_ld::{
    entity::{entity_types::EntityTypes, value_type::ValueType},
    value::types::TemporalValueType,
};
use cassiopeia_ngsi_v2::entity::entity_type::EntityType;
use vec1::{Vec1, vec1};

/// What a declaration holds besides its value member.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeclarationMembers {
    /// The `observedAt` template.
    pub observed_at: Option<TemplateSource>,
    /// The `unitCode` template, which only a Property holds.
    pub unit_code: Option<TemplateSource>,
    /// The sub-attributes.
    pub sub_attributes: SubAttributes<Written>,
}

/// The declaration `decision` gives the attribute, or metadata, `reference` reads, holding
/// `members`, or `None` for one left out, in a mapping for `entity_type`.
///
/// # Errors
/// Returns [`ScaffoldError::UriTemplate`] for an `object` or a `vocab` that can never render a URI,
/// which the rules never write.
pub fn declaration(
    entity_type: &EntityType,
    decision: Decision,
    reference: &RecordReference,
    members: DeclarationMembers,
) -> Result<Option<AttributeDeclaration<Written>>, ScaffoldError> {
    let DeclarationMembers {
        observed_at,
        unit_code,
        sub_attributes,
    } = members;
    let value = || reference.read(ReadMember::Value, PercentDecoding::AsServed);
    let qualifiers = Qualifiers::new(None, observed_at.map(text_qualifier), None);
    Ok(Some(match decision {
        Decision::Property(reading) => AttributeDeclaration::Property(property(reference, reading, unit_code, qualifiers, sub_attributes)),
        Decision::GeoProperty => AttributeDeclaration::GeoProperty(
            GeoPropertyDeclaration::builder()
                .value(GeoPropertyValue::new(
                    whole(reference.read(ReadMember::Geometry, PercentDecoding::AsServed)),
                    GeometryTarget::Preserve,
                    GeometryPolicy::default(),
                    CoordinateReading::FromText,
                ))
                .qualifiers(qualifiers)
                .sub_attributes(sub_attributes)
                .build(),
        ),
        Decision::LanguageProperty => AttributeDeclaration::LanguageProperty(
            LanguagePropertyDeclaration::builder()
                .value(LanguageValue::Whole(whole(value())))
                .reading(LanguageMapReading::Localized)
                .qualifiers(qualifiers)
                .sub_attributes(sub_attributes)
                .build(),
        ),
        Decision::VocabProperty => AttributeDeclaration::VocabProperty(
            VocabPropertyDeclaration::builder()
                .value(VocabPropertyValue::Terms {
                    terms: vec1![VocabTemplate::Template(uri(entity_type, reference.uri_read(ReadMember::Value))?)],
                    reading: None,
                })
                .qualifiers(qualifiers)
                .sub_attributes(sub_attributes)
                .build(),
        ),
        Decision::ListProperty => AttributeDeclaration::ListProperty(
            ListPropertyDeclaration::builder()
                .value(ListPropertyValue::new(
                    whole(value()),
                    ListConversion::named(None, None, GeometryTarget::Preserve),
                    GeometryPolicy::default(),
                ))
                .qualifiers(qualifiers)
                .sub_attributes(sub_attributes)
                .build(),
        ),
        Decision::ListRelationship => AttributeDeclaration::ListRelationship(
            ListRelationshipDeclaration::builder()
                .object_list(ObjectListDeclaration::Template(uri(entity_type, reference.uri_read(ReadMember::Value))?))
                .qualifiers(qualifiers)
                .sub_attributes(sub_attributes)
                .build(),
        ),
        Decision::JsonProperty => AttributeDeclaration::JsonProperty(
            JsonPropertyDeclaration::builder()
                .value(JsonPropertyValue::new(whole(value()), JsonConversion::named(None)))
                .qualifiers(qualifiers)
                .sub_attributes(sub_attributes)
                .build(),
        ),
        Decision::Relationship(form) => AttributeDeclaration::Relationship(relationship(entity_type, form, reference, qualifiers, sub_attributes)?),
        Decision::LeftOut => return Ok(None),
    }))
}

/// The Property `reference` reads as `reading` says, with `unit_code`, `qualifiers` and
/// `sub_attributes`.
fn property(
    reference: &RecordReference,
    reading: PropertyReading,
    unit_code: Option<TemplateSource>,
    qualifiers: Qualifiers<Written>,
    sub_attributes: SubAttributes<Written>,
) -> PropertyDeclaration<Written> {
    let (decoding, time) = match reading {
        PropertyReading::AsServed(decoding) => (decoding, None),
        PropertyReading::DateTime => (PercentDecoding::AsServed, Some(TemporalValueType::DateTime)),
    };
    PropertyDeclaration::builder()
        .value(PropertyValue::new(
            whole(reference.read(ReadMember::Value, decoding)),
            PropertyConversion::named(None, time, GeometryTarget::Preserve),
            GeometryPolicy::default(),
        ))
        .value_type(time.map(ValueType::from))
        .unit_code(unit_code.map(text_qualifier))
        .qualifiers(qualifiers)
        .sub_attributes(sub_attributes)
        .build()
}

/// The Relationship `reference` reads in a mapping for `entity_type`, its `object` written as `form`
/// says and its `objectType` naming the target known, with `qualifiers` and `sub_attributes`.
///
/// # Errors
/// Returns [`ScaffoldError::UriTemplate`] for an `object` that can never render a URI.
fn relationship(
    entity_type: &EntityType,
    form: ObjectForm,
    reference: &RecordReference,
    qualifiers: Qualifiers<Written>,
    sub_attributes: SubAttributes<Written>,
) -> Result<RelationshipDeclaration<Written>, ScaffoldError> {
    let whole = || uri(entity_type, reference.uri_read(ReadMember::Value));
    let (object, target) = match form {
        ObjectForm::Tested(target) => (
            RelationshipObjects::One(uri(entity_type, object(&reference.expression(ReadMember::Value), &target.name))?),
            Some(target),
        ),
        ObjectForm::Whole => (RelationshipObjects::One(whole()?), None),
        ObjectForm::List(target) => (RelationshipObjects::List(Vec1::new(whole()?)), target),
    };
    Ok(RelationshipDeclaration::builder()
        .object(object)
        .object_type(target.map(|KnownTarget { name, .. }| EntityTypes::from(Vec1::new(name))))
        .qualifiers(qualifiers)
        .sub_attributes(sub_attributes)
        .build())
}

/// The URI template `template` written for `entity_type` is.
///
/// # Errors
/// Returns [`ScaffoldError::UriTemplate`] for a template that can never render a URI.
pub fn uri(entity_type: &EntityType, template: TemplateSource) -> Result<UriTemplate, ScaffoldError> {
    UriTemplate::classify(&template, TemplateNamespaces::Entities).map_err(|source| ScaffoldError::UriTemplate {
        // The error names the type apart from the observation it was read from.
        entity_type: entity_type.clone(),
        template,
        source,
    })
}

/// A value read whole from `template`.
const fn whole(template: TemplateSource) -> ValueDeclaration<Written> {
    ValueDeclaration::Structured(StructuredValue::Template(template))
}

/// A qualifier read as text from `template`, as the mapping reader reads `observedAt` and `unitCode`.
const fn text_qualifier(template: TemplateSource) -> QualifierDeclaration<Written> {
    QualifierDeclaration::new(
        ValueDeclaration::Structured(StructuredValue::Template(template)),
        PropertyConversion::One(ValueReading::Text),
    )
}
