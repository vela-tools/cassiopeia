use crate::{
    compiled::declaration_compilation::DeclarationCompiler,
    declaration_trail::{DeclarationTrail, Nesting},
    document::{
        geo_property_declaration::GeoPropertyValue,
        json_property_declaration::JsonPropertyValue,
        language_property_declaration::LanguageValue,
        list_property_declaration::ListPropertyValue,
        member_declaration::MemberDeclaration,
        member_name::MemberName,
        property_declaration::PropertyValue,
        structured_value::StructuredValue,
        template_form::{Compiled, Written},
        value_declaration::ValueDeclaration,
        value_part::ValuePart,
        vocab_property_declaration::VocabPropertyValue,
        vocab_template::VocabTemplate,
    },
    error::Result,
    template::CompiledTemplate,
    template_site::TemplateSite,
};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use indexmap::IndexMap;

/// The values of a declaration, compiled: every template a value declaration of each attribute type
/// holds, each reported at the declaration that holds it.
impl DeclarationCompiler<'_> {
    /// Compiles the value the declaration `name` reads.
    pub(crate) fn value(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        value: &ValueDeclaration<Written>,
    ) -> Result<ValueDeclaration<Compiled>> {
        let site = || TemplateSite::Attribute(DeclarationTrail::path_of(owners, name));
        Ok(match value {
            ValueDeclaration::Template(template) => ValueDeclaration::Template(self.template(template, site())?),
            // The compiled model owns its literal, held apart from the document it was compiled from.
            ValueDeclaration::Literal(literal) => ValueDeclaration::Literal(literal.clone()),
            ValueDeclaration::Object(members) => ValueDeclaration::Object(self.members(owners, name, members)?),
            ValueDeclaration::Array(items) => ValueDeclaration::Array(self.items(owners, name, items)?),
            ValueDeclaration::Parts(parts) => ValueDeclaration::Parts(
                parts
                    .iter()
                    .map(|part| match part {
                        ValuePart::Template(template) => self.template(template, site()),
                        // A part that is not text reads no field and is joined as its JSON text.
                        ValuePart::Literal(literal) => Ok(CompiledTemplate::Static(literal.to_string())),
                    })
                    .collect::<Result<Vec<CompiledTemplate>>>()?,
            ),
            ValueDeclaration::Members(members) => {
                let frame = DeclarationTrail::below(name, Nesting::Member, owners);
                ValueDeclaration::Members(
                    members
                        .iter()
                        // The compiled model owns its names, held apart from the document it was compiled from.
                        .map(|(member, declaration)| Ok((member.clone(), self.member(Some(&frame), member, declaration)?)))
                        .collect::<Result<IndexMap<NameBuf, MemberDeclaration<Compiled>>>>()?,
                )
            }
        })
    }

    /// Compiles the members of a structure the declaration `name` reads, each at the declaration.
    fn members(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        members: &IndexMap<MemberName, StructuredValue<Written>>,
    ) -> Result<IndexMap<MemberName, StructuredValue<Compiled>>> {
        members
            .iter()
            // The compiled model owns its member names, held apart from the document it was compiled from.
            .map(|(member, value)| Ok((member.clone(), self.structured(owners, name, value)?)))
            .collect()
    }

    /// Compiles the items of a structure the declaration `name` reads, each at the declaration.
    fn items(&mut self, owners: Option<&DeclarationTrail<'_>>, name: &NameBuf, items: &[StructuredValue<Written>]) -> Result<Vec<StructuredValue<Compiled>>> {
        items.iter().map(|item| self.structured(owners, name, item)).collect()
    }

    /// Compiles one member or item of a structure the declaration `name` reads.
    fn structured(&mut self, owners: Option<&DeclarationTrail<'_>>, name: &NameBuf, value: &StructuredValue<Written>) -> Result<StructuredValue<Compiled>> {
        Ok(match value {
            StructuredValue::Template(template) => {
                StructuredValue::Template(self.template(template, TemplateSite::Attribute(DeclarationTrail::path_of(owners, name)))?)
            }
            // The compiled model owns its literal, held apart from the document it was compiled from.
            StructuredValue::Literal(literal) => StructuredValue::Literal(literal.clone()),
            StructuredValue::Object(members) => StructuredValue::Object(self.members(owners, name, members)?),
            StructuredValue::Array(items) => StructuredValue::Array(self.items(owners, name, items)?),
        })
    }

    /// Compiles one member of a structured value.
    fn member(&mut self, owners: Option<&DeclarationTrail<'_>>, name: &NameBuf, member: &MemberDeclaration<Written>) -> Result<MemberDeclaration<Compiled>> {
        Ok(match member {
            MemberDeclaration::Property(value) => MemberDeclaration::Property(self.property_value(owners, name, value)?),
            MemberDeclaration::GeoProperty(value) => MemberDeclaration::GeoProperty(self.geo_property_value(owners, name, value)?),
            MemberDeclaration::LanguageProperty(value) => MemberDeclaration::LanguageProperty(self.language_value(owners, name, value)?),
            MemberDeclaration::VocabProperty(value) => MemberDeclaration::VocabProperty(self.vocab_property_value(owners, name, value)?),
            MemberDeclaration::ListProperty(value) => MemberDeclaration::ListProperty(self.list_property_value(owners, name, value)?),
            MemberDeclaration::JsonProperty(value) => MemberDeclaration::JsonProperty(self.json_property_value(owners, name, value)?),
        })
    }

    /// Compiles a `Property`'s value.
    pub(crate) fn property_value(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        value: &PropertyValue<Written>,
    ) -> Result<PropertyValue<Compiled>> {
        Ok(PropertyValue::new(self.value(owners, name, value.value())?, value.reading(), value.geometry()))
    }

    /// Compiles a `GeoProperty`'s geometry.
    pub(crate) fn geo_property_value(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        value: &GeoPropertyValue<Written>,
    ) -> Result<GeoPropertyValue<Compiled>> {
        Ok(GeoPropertyValue::new(
            self.value(owners, name, value.value())?,
            value.target(),
            value.geometry(),
            value.coordinates(),
        ))
    }

    /// Compiles a `VocabProperty`'s `vocab`.
    pub(crate) fn vocab_property_value(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        value: &VocabPropertyValue<Written>,
    ) -> Result<VocabPropertyValue<Compiled>> {
        let site = || TemplateSite::Attribute(DeclarationTrail::path_of(owners, name));
        Ok(match value {
            VocabPropertyValue::Terms { terms, reading } => VocabPropertyValue::Terms {
                terms: terms.try_mapped_ref(|term| -> Result<VocabTemplate<Compiled>> {
                    Ok(match term {
                        // The compiled model owns its values, held apart from the document it was compiled from.
                        VocabTemplate::Literal(literal) => VocabTemplate::Literal(literal.clone()),
                        VocabTemplate::Template(template) => VocabTemplate::Template(self.uri(template, site())?),
                    })
                })?,
                reading: *reading,
            },
            VocabPropertyValue::V4 { value, reading } => VocabPropertyValue::V4 {
                value: self.value(owners, name, value)?,
                reading: *reading,
            },
        })
    }

    /// Compiles a `ListProperty`'s `valueList`.
    pub(crate) fn list_property_value(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        value: &ListPropertyValue<Written>,
    ) -> Result<ListPropertyValue<Compiled>> {
        Ok(ListPropertyValue::new(
            self.value(owners, name, value.value())?,
            value.reading(),
            value.geometry(),
        ))
    }

    /// Compiles a `JsonProperty`'s `json`.
    pub(crate) fn json_property_value(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        value: &JsonPropertyValue<Written>,
    ) -> Result<JsonPropertyValue<Compiled>> {
        Ok(JsonPropertyValue::new(self.value(owners, name, value.value())?, value.reading()))
    }

    /// Compiles a `LanguageProperty`'s `languageMap`. Each entry is reported under the declaration
    /// holding it, since an entry carries no attribute name of its own.
    pub(crate) fn language_value(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        value: &LanguageValue<Written>,
    ) -> Result<LanguageValue<Compiled>> {
        Ok(match value {
            LanguageValue::Map(entries) => LanguageValue::Map(
                entries
                    .iter()
                    // The compiled model owns its tags, held apart from the document it was compiled from.
                    .map(|(language, entry)| Ok((language.clone(), self.value(owners, name, entry)?)))
                    .collect::<Result<_>>()?,
            ),
            LanguageValue::Whole(whole) => LanguageValue::Whole(self.value(owners, name, whole)?),
        })
    }
}
