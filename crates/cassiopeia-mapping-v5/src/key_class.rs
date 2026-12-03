//! What each key of an attribute declaration is, decided by the declaration's type alone: the one
//! place the member tables of ETSI GS CIM 009 v1.9.1 and the admission of directives are encoded.

use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, name::NameBuf, reserved_member::ReservedName};

/// The members every attribute type takes besides its value member (ETSI GS CIM 009 v1.9.1 clauses
/// 4.5.2.2, 4.5.5 and 4.22).
const QUALIFIERS: [&str; 3] = ["datasetId", "observedAt", "expiresAt"];

/// The members a broker generates (clause 4.5.2.2, "System Generated").
const SYSTEM_GENERATED: [&str; 4] = ["createdAt", "modifiedAt", "deletedAt", "instanceId"];

/// The members a broker writes only when it answers: previous values in notifications and the
/// entities of linked entity retrieval (clauses 4.5.2.2, 4.5.20.2 and 4.5.23.2).
const OUTPUT_ONLY: [&str; 9] = [
    "previousValue",
    "previousLanguageMap",
    "previousVocab",
    "previousValueList",
    "previousJson",
    "previousObject",
    "previousObjectList",
    "entity",
    "entityList",
];

/// The member that signs an attribute (clause 4.5.2.2 with annex C.11).
const PROOF: &str = "ngsildproof";

/// The members of one attribute type or another, which every type that does not list one refuses
/// rather than reading it as a sub-attribute.
const MEMBERS_OF_SOME_TYPE: [&str; 10] = [
    "value",
    "languageMap",
    "vocab",
    "valueList",
    "json",
    "object",
    "objectList",
    "valueType",
    "unitCode",
    "objectType",
];

/// A directive: Cassiopeia's own instruction in an attribute declaration, for what NGSI-LD has no
/// member for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Directive {
    /// `as`, the reading of the value.
    As,
    /// `geometry`, the geometry a value is built as.
    Geometry,
    /// `each`, the list the declaration gives one instance per item of.
    Each,
}

/// What one key of an attribute declaration is, decided by the declaration's type alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyClass {
    /// `type`.
    Type,
    /// The value member of the type.
    ValueMember,
    /// A member of the type other than its value member.
    Member,
    /// A directive the type admits.
    Directive(Directive),
    /// A directive the type does not admit, which no sub-attribute takes the name of either.
    UnadmittedDirective(Directive),
    /// A member of another type.
    MemberOfAnotherType,
    /// A member a broker generates.
    SystemGenerated,
    /// A member a broker writes only when it answers.
    OutputOnly,
    /// The member that signs an attribute.
    Proof,
    /// A name the core context keeps from attributes.
    Reserved(ReservedName),
    /// A sub-attribute.
    SubAttribute,
}

/// The value member of `kind` (Tables 5.2.5-1 to 5.2.38-1).
#[must_use]
pub const fn value_member(kind: NgsiLdAttributeKind) -> &'static str {
    match kind {
        NgsiLdAttributeKind::Property | NgsiLdAttributeKind::GeoProperty => "value",
        NgsiLdAttributeKind::LanguageProperty => "languageMap",
        NgsiLdAttributeKind::VocabProperty => "vocab",
        NgsiLdAttributeKind::ListProperty => "valueList",
        NgsiLdAttributeKind::JsonProperty => "json",
        NgsiLdAttributeKind::Relationship => "object",
        NgsiLdAttributeKind::ListRelationship => "objectList",
    }
}

/// The members of `kind` besides `type`, its value member and the qualifiers every type takes.
const fn own_members(kind: NgsiLdAttributeKind) -> &'static [&'static str] {
    match kind {
        NgsiLdAttributeKind::Property => &["valueType", "unitCode"],
        NgsiLdAttributeKind::GeoProperty
        | NgsiLdAttributeKind::LanguageProperty
        | NgsiLdAttributeKind::VocabProperty
        | NgsiLdAttributeKind::ListProperty
        | NgsiLdAttributeKind::JsonProperty => &["valueType"],
        NgsiLdAttributeKind::Relationship | NgsiLdAttributeKind::ListRelationship => &["objectType"],
    }
}

/// The directives `kind` admits: `each` for every type, since an instance per item is an instance
/// of any type (ETSI GS CIM 009 v1.9.1 clause 4.5.5).
const fn directives(kind: NgsiLdAttributeKind) -> &'static [Directive] {
    match kind {
        NgsiLdAttributeKind::Property | NgsiLdAttributeKind::ListProperty => &[Directive::As, Directive::Geometry, Directive::Each],
        NgsiLdAttributeKind::GeoProperty => &[Directive::Geometry, Directive::Each],
        NgsiLdAttributeKind::VocabProperty | NgsiLdAttributeKind::JsonProperty => &[Directive::As, Directive::Each],
        NgsiLdAttributeKind::LanguageProperty | NgsiLdAttributeKind::Relationship | NgsiLdAttributeKind::ListRelationship => &[Directive::Each],
    }
}

/// What `key` is in a declaration of `kind`: the one place the member tables of ETSI GS CIM 009
/// v1.9.1 and the admission of directives are encoded.
#[must_use]
pub fn classify(kind: NgsiLdAttributeKind, key: &str) -> KeyClass {
    let directive = match key {
        "as" => Some(Directive::As),
        "geometry" => Some(Directive::Geometry),
        "each" => Some(Directive::Each),
        _other => None,
    };
    if key == "type" {
        KeyClass::Type
    } else if key == value_member(kind) {
        KeyClass::ValueMember
    } else if QUALIFIERS.contains(&key) || own_members(kind).contains(&key) {
        KeyClass::Member
    } else if let Some(directive) = directive {
        if directives(kind).contains(&directive) {
            KeyClass::Directive(directive)
        } else {
            KeyClass::UnadmittedDirective(directive)
        }
    } else if MEMBERS_OF_SOME_TYPE.contains(&key) {
        KeyClass::MemberOfAnotherType
    } else if SYSTEM_GENERATED.contains(&key) {
        KeyClass::SystemGenerated
    } else if OUTPUT_ONLY.contains(&key) {
        KeyClass::OutputOnly
    } else if key == PROOF {
        KeyClass::Proof
    } else {
        NameBuf::new(key)
            .ok()
            .and_then(|name| ReservedName::of(&name))
            .map_or(KeyClass::SubAttribute, KeyClass::Reserved)
    }
}

#[cfg(test)]
mod tests {
    use crate::key_class::{Directive, KeyClass, classify};
    use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
    use pretty_assertions::assert_eq;
    use strum::IntoEnumIterator;

    #[test]
    fn a_property_partitions_its_keys_into_members_directives_and_sub_attributes() {
        for (key, class) in [
            ("type", KeyClass::Type),
            ("value", KeyClass::ValueMember),
            ("unitCode", KeyClass::Member),
            ("observedAt", KeyClass::Member),
            ("as", KeyClass::Directive(Directive::As)),
            ("geometry", KeyClass::Directive(Directive::Geometry)),
            ("each", KeyClass::Directive(Directive::Each)),
            ("objectType", KeyClass::MemberOfAnotherType),
            ("createdAt", KeyClass::SystemGenerated),
            ("previousValue", KeyClass::OutputOnly),
            ("ngsildproof", KeyClass::Proof),
            ("accuracy", KeyClass::SubAttribute),
            ("obsevedAt", KeyClass::SubAttribute),
        ] {
            assert_eq!(classify(NgsiLdAttributeKind::Property, key), class, "{key}");
        }
    }

    #[test]
    fn a_member_or_directive_of_another_type_is_refused_by_the_type_that_lacks_it() {
        assert_eq!(classify(NgsiLdAttributeKind::GeoProperty, "unitCode"), KeyClass::MemberOfAnotherType);
        assert_eq!(classify(NgsiLdAttributeKind::Relationship, "valueType"), KeyClass::MemberOfAnotherType);
        assert_eq!(classify(NgsiLdAttributeKind::LanguageProperty, "value"), KeyClass::MemberOfAnotherType);
        assert_eq!(classify(NgsiLdAttributeKind::Relationship, "as"), KeyClass::UnadmittedDirective(Directive::As));
        assert_eq!(
            classify(NgsiLdAttributeKind::VocabProperty, "geometry"),
            KeyClass::UnadmittedDirective(Directive::Geometry)
        );
    }

    #[test]
    fn every_type_takes_each_as_a_directive() {
        for kind in NgsiLdAttributeKind::iter() {
            assert_eq!(classify(kind, "each"), KeyClass::Directive(Directive::Each), "{kind}");
        }
    }

    #[test]
    fn every_type_has_its_own_value_member() {
        for (kind, member) in [
            (NgsiLdAttributeKind::GeoProperty, "value"),
            (NgsiLdAttributeKind::LanguageProperty, "languageMap"),
            (NgsiLdAttributeKind::VocabProperty, "vocab"),
            (NgsiLdAttributeKind::ListProperty, "valueList"),
            (NgsiLdAttributeKind::JsonProperty, "json"),
            (NgsiLdAttributeKind::Relationship, "object"),
            (NgsiLdAttributeKind::ListRelationship, "objectList"),
        ] {
            assert_eq!(classify(kind, member), KeyClass::ValueMember, "{kind}");
        }
    }
}
