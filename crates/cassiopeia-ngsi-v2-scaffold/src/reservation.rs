use cassiopeia_mapping_v5::{
    entity_keys::{ENTITY_MEMBERS, GEO_PROPERTIES},
    key_class::{KeyClass, classify},
};
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, name::NameBuf, reserved_member::ReservedName};
use derive_more::Display;

/// Why a name is written followed by `_`: the mapping reader would read it as anything but an
/// attribute at the entity level, or as anything but a sub-attribute inside a declaration, and refuse
/// the whole mapping.
///
/// The names are the reader's own, from the classification it applies to the keys of an entity
/// template and of a declaration, compared exactly, as JSON-LD compares terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
pub enum Reservation {
    /// A member of the entity or a directive of its template: `each`, `id`, `type`, `dataModel`,
    /// `scope` or `expiresAt`.
    #[display("the mapping reader reads it as a member of the entity template")]
    EntityMember,
    /// A name NGSI-LD keeps from an attribute (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
    #[display("{_0}")]
    Kept(ReservedName),
    /// `location`, `observationSpace` or `operationSpace` of an attribute that is no `GeoProperty`
    /// (clause 4.7.1).
    #[display("it is no location, while NGSI-LD makes an attribute of that name a GeoProperty")]
    NoLocation,
    /// A key a declaration reads as one of its own members or directives.
    #[display("the mapping reader reads it inside a declaration as a member or a directive")]
    DeclarationKey,
}

/// Where a name is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamingLevel {
    /// As an attribute of the entity.
    Entity,
    /// As a sub-attribute of a declaration of this type.
    Declaration(NgsiLdAttributeKind),
}

impl NamingLevel {
    /// Why `name`, written here for a declaration of `kind`, is followed by `_`, if it is.
    #[must_use]
    pub fn reservation(self, name: &NameBuf, kind: NgsiLdAttributeKind) -> Option<Reservation> {
        match self {
            NamingLevel::Entity if ENTITY_MEMBERS.contains(&name.as_str()) => Some(Reservation::EntityMember),
            NamingLevel::Entity if GEO_PROPERTIES.contains(&name.as_str()) && kind != NgsiLdAttributeKind::GeoProperty => Some(Reservation::NoLocation),
            NamingLevel::Entity => ReservedName::of(name).map(Reservation::Kept),
            NamingLevel::Declaration(parent) => match classify(parent, name.as_str()) {
                KeyClass::SubAttribute => None,
                KeyClass::Type
                | KeyClass::ValueMember
                | KeyClass::Member
                | KeyClass::Directive(_)
                | KeyClass::UnadmittedDirective(_)
                | KeyClass::MemberOfAnotherType
                | KeyClass::SystemGenerated
                | KeyClass::OutputOnly
                | KeyClass::Proof
                | KeyClass::Reserved(_) => Some(Reservation::DeclarationKey),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        reservation::{NamingLevel, Reservation},
        test_case::Case,
        test_cases::{
            directive_metadata,
            entity_directive_names,
            entity_member_names,
            generated_or_output_only_metadata,
            location_of_text,
            member_metadata,
            non_reified_property_names,
            reserved_metadata,
            value_member_metadata,
        },
    };
    use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, name::NameBuf};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};

    fn at(level: NamingLevel, name: &str, kind: NgsiLdAttributeKind) -> Option<Reservation> {
        level.reservation(&NameBuf::new(name).unwrap(), kind)
    }

    #[test]
    fn the_members_and_directives_of_an_entity_template_are_reserved_there() {
        for name in ["scope", "expiresAt", "each", "dataModel", "id", "type"] {
            assert_eq!(
                at(NamingLevel::Entity, name, NgsiLdAttributeKind::Property),
                Some(Reservation::EntityMember),
                "{name}"
            );
        }
    }

    #[test]
    fn the_non_reified_properties_are_reserved_at_the_entity_level() {
        for name in ["unitCode", "observedAt", "datasetId", "createdAt", "lang"] {
            assert!(
                matches!(at(NamingLevel::Entity, name, NgsiLdAttributeKind::Property), Some(Reservation::Kept(_))),
                "{name}"
            );
        }
    }

    #[test]
    fn a_location_name_is_reserved_for_a_geo_property() {
        assert_eq!(
            at(NamingLevel::Entity, "location", NgsiLdAttributeKind::Property),
            Some(Reservation::NoLocation)
        );
        assert_eq!(at(NamingLevel::Entity, "location", NgsiLdAttributeKind::GeoProperty), None);
    }

    #[test]
    fn names_a_declaration_reads_as_its_own_are_reserved_inside_one() {
        for name in [
            "value",
            "object",
            "json",
            "observedAt",
            "datasetId",
            "expiresAt",
            "valueType",
            "objectType",
            "as",
            "geometry",
            "each",
            "createdAt",
            "instanceId",
            "previousValue",
            "entity",
            "ngsildproof",
            "type",
            "id",
            "scope",
            "lastUsedAt",
            "lang",
            "unitCode",
        ] {
            assert_eq!(
                at(NamingLevel::Declaration(NgsiLdAttributeKind::Property), name, NgsiLdAttributeKind::Property),
                Some(Reservation::DeclarationKey),
                "{name}"
            );
        }
        assert_eq!(
            at(
                NamingLevel::Declaration(NgsiLdAttributeKind::Property),
                "accuracy",
                NgsiLdAttributeKind::Property
            ),
            None
        );
    }

    #[test]
    fn as_and_value_name_attributes_at_the_entity_level() {
        for name in ["as", "geometry", "value", "object"] {
            assert_eq!(at(NamingLevel::Entity, name, NgsiLdAttributeKind::Property), None, "{name}");
        }
    }

    /// Asserts that the attributes of `case`, served as `served`, are each written followed by `_`,
    /// reading the record by the served name, with one note each.
    fn assert_attributes_underscored(case: &Case, served: &[&str], why: &str) {
        let scaffolded = case.scaffolded();

        assert_eq!(scaffolded.attributes(), served.iter().map(|name| format!("{name}_")).collect::<Vec<_>>());
        for name in served {
            assert_eq!(
                scaffolded.member(&format!("{name}_")),
                Some(&json!({"value": format!("{{{{ attributes.{name}.value }}}}")})),
                "{name}"
            );
        }
        assert_eq!(
            scaffolded.notes(),
            served
                .iter()
                .map(|name| format!("`Device`: `{name}` is written as `{name}_`: {why}"))
                .collect::<Vec<_>>()
        );
    }

    /// Asserts that the metadata of `case`, served as `served` on the `Number` `n`, are each written
    /// as a sub-attribute followed by `_`, reading the record by the served name, with one note each.
    fn assert_metadata_underscored(case: &Case, served: &[&str]) {
        let scaffolded = case.scaffolded();
        let mut expected = Map::new();
        expected.insert("value".to_owned(), json!("{{ attributes.n.value }}"));
        for name in served {
            expected.insert(format!("{name}_"), json!({"value": format!("{{{{ attributes.n.metadata.{name}.value }}}}")}));
        }

        assert_eq!(scaffolded.member("n"), Some(&Value::Object(expected)));
        assert_eq!(
            scaffolded.notes(),
            served
                .iter()
                .map(|name| format!(
                    "`Device`: the metadata `{name}` of `n` is written as `{name}_`: the mapping reader reads it inside a declaration as a member or a directive"
                ))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn an_entity_member_name_gets_an_underscore() {
        assert_attributes_underscored(
            &entity_member_names(),
            &["scope", "expiresAt"],
            "the mapping reader reads it as a member of the entity template",
        );
    }

    #[test]
    fn an_entity_directive_name_gets_an_underscore() {
        assert_attributes_underscored(
            &entity_directive_names(),
            &["each", "dataModel"],
            "the mapping reader reads it as a member of the entity template",
        );
    }

    #[test]
    fn a_non_reified_property_name_gets_an_underscore() {
        let scaffolded = non_reified_property_names().scaffolded();

        assert_eq!(scaffolded.attributes(), ["unitCode_", "observedAt_", "datasetId_", "createdAt_", "lang_"]);
        assert_eq!(
            scaffolded.notes(),
            ["unitCode", "observedAt", "datasetId", "createdAt", "lang"]
                .map(|name| format!("`Device`: `{name}` is written as `{name}_`: the core context defines `{name}` as a non-reified Property"))
        );
    }

    #[test]
    fn a_value_member_metadata_gets_an_underscore() {
        assert_metadata_underscored(&value_member_metadata(), &["value", "object", "json"]);
    }

    #[test]
    fn a_member_metadata_gets_an_underscore() {
        assert_metadata_underscored(&member_metadata(), &["observedAt", "datasetId", "expiresAt", "valueType", "objectType"]);
    }

    #[test]
    fn a_directive_metadata_gets_an_underscore() {
        assert_metadata_underscored(&directive_metadata(), &["as", "geometry", "each"]);
    }

    #[test]
    fn a_generated_or_output_only_metadata_gets_an_underscore() {
        assert_metadata_underscored(
            &generated_or_output_only_metadata(),
            &["createdAt", "instanceId", "previousValue", "entity", "ngsildproof"],
        );
    }

    #[test]
    fn a_reserved_metadata_gets_an_underscore() {
        assert_metadata_underscored(&reserved_metadata(), &["type", "id", "scope", "lastUsedAt", "lang"]);
    }

    #[test]
    fn a_location_that_is_no_location_gets_an_underscore() {
        assert_attributes_underscored(
            &location_of_text(),
            &["location"],
            "it is no location, while NGSI-LD makes an attribute of that name a GeoProperty",
        );
    }
}
