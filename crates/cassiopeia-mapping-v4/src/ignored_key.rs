use crate::document_key::DocumentKey;
use cassiopeia_mapping::declaration_site::DeclarationSite;
use getset::Getters;
use strum::{Display, IntoStaticStr};

/// A key the mapping format defines that has no effect where a document declares it.
///
/// Every variant exists for mapping format v4 only, and is removed with it: each names a key a v4
/// document can declare without effect.
#[derive(Clone, Copy, Debug, Eq, IntoStaticStr, PartialEq)]
#[strum(serialize_all = "camelCase")]
pub enum IneffectiveKey {
    /// A target's `sourceField`, which nothing reads: a relationship's object is the entity its
    /// `source` names.
    SourceField,
    /// A target's `idPattern`, which nothing reads, for the same reason as `sourceField`.
    IdPattern,
    /// A `syntheticEntity` on an attribute that no entity is written from: anything but a top-level
    /// Relationship or `ListRelationship` of the document, which links the main entity to the one it
    /// writes.
    SyntheticEntity,
    /// A `unitCode` on an attribute that is not a `Property`, the only type that carries one (ETSI GS
    /// CIM 009 v1.9.1 Table 5.2.5-1).
    UnitCode,
    /// A key a qualifier (`observedAt`, `datasetId`, `expiresAt` or `unitCode`) declares that a
    /// qualifier does not take: it is one plain value.
    QualifierMember(QualifierMember),
    /// A qualifier that declares no `source`, so it qualifies nothing.
    QualifierSource,
    /// `properties` on a member of a structured value, or on a `languageMap` entry, which is part of
    /// a value rather than an attribute and so has no sub-attributes.
    ValueMemberProperties,
    /// A member of a structured value declared as a relationship, which is a link rather than a
    /// value.
    RelationshipMember,
    /// A relationship without a `target`, whose object names no entity type.
    RelationshipTarget,
    /// A relationship with a `target` but no `source`, whose object names no entity.
    RelationshipSource,
}

/// A key of a qualifier declaration that a qualifier, one plain value, does not take.
#[derive(Clone, Copy, Debug, Display, Eq, PartialEq)]
#[strum(serialize_all = "camelCase")]
pub enum QualifierMember {
    /// A `type` other than `Property`.
    Type,
    /// `properties`, sub-attributes of the qualifier.
    Properties,
    /// `mappings`, which build a structured value.
    Mappings,
    /// `languageMap`, the entries of a `LanguageProperty`.
    LanguageMap,
    /// `geometry`, the conversion policy of a geometry.
    Geometry,
    /// `target`, the entity a relationship points at.
    Target,
    /// `valueType`, the datatype of an attribute's value.
    ValueType,
}

/// Why a key a mapping document declares is ignored.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IgnoredKeyKind {
    /// A key the declaration does not read.
    Unknown(DocumentKey),
    /// A key the mapping format defines, which has no effect where it is declared.
    WithoutEffect(IneffectiveKey),
}

/// A key a mapping document declares that loading the mapping ignores, so whatever it declares has
/// no effect on the entities the mapping writes.
///
/// The mapping still loads: the key is reported, once, before any record is read.
#[derive(Clone, Debug, Eq, Getters, PartialEq)]
#[getset(get = "pub")]
pub struct IgnoredKey {
    /// The declaration holding the key.
    site: DeclarationSite,
    /// Which key it is, and why it is ignored.
    kind: IgnoredKeyKind,
}

impl IgnoredKey {
    /// The key `kind` names, held by the declaration at `site`.
    #[must_use]
    pub const fn new(site: DeclarationSite, kind: IgnoredKeyKind) -> IgnoredKey {
        IgnoredKey { site, kind }
    }
}

#[cfg(test)]
mod tests {
    use crate::ignored_key::{IneffectiveKey, QualifierMember};
    use pretty_assertions::assert_eq;

    #[test]
    fn each_target_key_is_named_as_the_document_spells_it() {
        assert_eq!(<&str>::from(IneffectiveKey::SourceField), "sourceField");
        assert_eq!(<&str>::from(IneffectiveKey::IdPattern), "idPattern");
    }

    #[test]
    fn each_qualifier_member_renders_as_the_document_spells_it() {
        assert_eq!(QualifierMember::LanguageMap.to_string(), "languageMap");
        assert_eq!(QualifierMember::ValueType.to_string(), "valueType");
    }
}
