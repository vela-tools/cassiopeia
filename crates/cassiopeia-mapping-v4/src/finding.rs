use crate::ignored_key::{IgnoredKey, IgnoredKeyKind, IneffectiveKey, QualifierMember};
use cassiopeia_diagnostic::code::mapping_code::MappingCode;
use cassiopeia_mapping::mapping_finding::MappingFinding;

/// The finding an ignored key is reported as: counted under the code its kind names, beneath the
/// document's top-level attribute it is found in, and named down to the declaration holding it, with
/// what to do about it.
#[must_use]
pub(crate) fn finding(ignored: &IgnoredKey) -> MappingFinding {
    let code = match ignored.kind() {
        IgnoredKeyKind::Unknown(_) => MappingCode::V4UnknownKey,
        IgnoredKeyKind::WithoutEffect(_) => MappingCode::V4KeyWithoutEffect,
    };
    // The finding owns the attribute's name, since it outlives the document it is read from.
    MappingFinding::new(code, ignored.site().top_level_attribute().clone(), cause(ignored))
}

/// The declaration holding the key, the key, and what to do about it.
pub(crate) fn cause(ignored: &IgnoredKey) -> String {
    let site = ignored.site();
    match ignored.kind() {
        IgnoredKeyKind::Unknown(key) => format!("{site} declares `{key}`, which it does not read: correct the key or remove it"),
        IgnoredKeyKind::WithoutEffect(key @ (IneffectiveKey::SourceField | IneffectiveKey::IdPattern)) => {
            let key: &str = key.into();
            format!("{site} declares `{key}`, which nothing reads, since a relationship's object is the entity its `source` names: remove the key")
        }
        IgnoredKeyKind::WithoutEffect(IneffectiveKey::SyntheticEntity) => format!(
            "{site} declares a `syntheticEntity`, which is written only from a top-level Relationship or ListRelationship of the mapping, so no entity is written for it: declare it there or remove it"
        ),
        IgnoredKeyKind::WithoutEffect(IneffectiveKey::UnitCode) => {
            format!("{site} declares a `unitCode`, which only a Property carries (ETSI GS CIM 009 v1.9.1 Table 5.2.5-1), so it is not written: remove it")
        }
        IgnoredKeyKind::WithoutEffect(IneffectiveKey::QualifierMember(QualifierMember::Type)) => {
            format!("{site} declares a `type` other than Property, which a qualifier does not take, so it is read as a Property: remove the `type`")
        }
        IgnoredKeyKind::WithoutEffect(IneffectiveKey::QualifierMember(member)) => {
            format!("{site} declares `{member}`, which a qualifier, one plain value, does not take, so it has no effect: remove it")
        }
        IgnoredKeyKind::WithoutEffect(IneffectiveKey::QualifierSource) => {
            format!("{site} declares no `source`, so the qualifier is not written: declare its `source` or remove it")
        }
        IgnoredKeyKind::WithoutEffect(IneffectiveKey::ValueMemberProperties) => format!(
            "{site} declares `properties`, which part of a value, a member under `mappings` or a `languageMap` entry, does not take, so they are not written: remove them"
        ),
        IgnoredKeyKind::WithoutEffect(IneffectiveKey::RelationshipMember) => {
            format!("{site} is a relationship, which a member of a structured value cannot be, so it is not written: declare it as an attribute or remove it")
        }
        IgnoredKeyKind::WithoutEffect(IneffectiveKey::RelationshipTarget) => {
            format!("{site} is a relationship without a `target`, so no object is written for it: declare its `target` or remove it")
        }
        IgnoredKeyKind::WithoutEffect(IneffectiveKey::RelationshipSource) => {
            format!("{site} declares a `target` but no `source`, so no object is written for it: declare its `source` or remove it")
        }
    }
}
