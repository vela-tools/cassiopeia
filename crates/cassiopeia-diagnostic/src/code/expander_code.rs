use strum::{Display, EnumCount, EnumIter, EnumMessage};

/// Why an entity a source record describes, or the record as a whole, could not be expanded into
/// fragments.
///
/// Each entity of a record stands on its own, so a code that keeps one entity from being written
/// costs no other entity of the record.
#[derive(Clone, Copy, Debug, Display, EnumCount, EnumIter, EnumMessage, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[strum(serialize_all = "kebab-case")]
pub enum ExpanderCode {
    /// An entity's identity resolved to nothing for a record, so the record names no entity of that
    /// template, and only its other entities were written.
    IdAbsent,
    /// An entity's identity could not be minted into a URN, because its template failed to render,
    /// its entity type cannot form a URN, or a relationship it declares has no `source` to mint
    /// from, so the entity was not written.
    IdUnresolvable,
    /// An entity's `scope` template failed to render for the record, so the entity was not written.
    ScopeUnresolvable,
    /// An entity's `scope` resolved for the record to a value that cannot be the scope of a written
    /// entity: text that is no legal NGSI-LD scope, the NGSI-LD Null, or a value that is not text
    /// (ETSI GS CIM 009 v1.9.1 clause 4.18), so the entity was not written.
    ScopeUnreadable,
    /// The entity `expiresAt` a record resolved to reads as no instant, so the entity publishes
    /// without the member (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
    ExpiresAtUnreadable,
    /// An entity's `expiresAt` template failed to render for a record, so the entity was not
    /// written.
    ExpiresAtUnresolvable,
    /// A relationship's source, or its synthetic entity's identity, failed to render for a record,
    /// so the entity was kept without that link and without the synthetic entity it would have named.
    RelationshipUnresolvable,
    /// The record's source collection is bound to no mapping.
    CollectionUnmatched,
    /// The record carries no source collection, which a collections binding requires.
    CollectionMissing,
    /// An entity's `id` rendered as no absolute URI, or as a `urn:` URI that is no URN (ETSI GS CIM
    /// 009 v1.9.1 clause 4.5.1), so the entity was not written.
    IdNotAUri,
    /// A boolean, an array or an object was inserted into a composite `id`, `object` or `objectList`
    /// element, whose text would name what the source never named, so the entity, or that object,
    /// was not written.
    UriValueNotText,
    /// A Relationship's `object`, or a `ListRelationship`'s `objectList` element, rendered as no
    /// absolute URI, or as a `urn:` URI that is no URN (ETSI GS CIM 009 v1.9.1 Tables 5.2.6-1 and
    /// 5.2.37-1), so that object was left out, and with none left, the relationship.
    ObjectNotAUri,
    /// An entity template's `each` failed to render for a record, so the record produced no entity
    /// of that template, and only its other entities were written.
    EachUnresolvable,
}

#[cfg(test)]
mod tests {
    use crate::code::{diagnostic_code::DiagnosticCode, expander_code::ExpanderCode};
    use pretty_assertions::assert_eq;

    #[test]
    fn an_expander_code_renders_a_kebab_case_token() {
        assert_eq!(ExpanderCode::CollectionUnmatched.to_string(), "collection-unmatched");
        assert_eq!(ExpanderCode::ExpiresAtUnreadable.to_string(), "expires-at-unreadable");
        assert_eq!(ExpanderCode::ExpiresAtUnresolvable.to_string(), "expires-at-unresolvable");
        assert_eq!(ExpanderCode::RelationshipUnresolvable.to_string(), "relationship-unresolvable");
    }

    #[test]
    fn each_reason_an_entity_is_not_written_for_its_identity_or_scope_renders_its_own_code() {
        assert_eq!(DiagnosticCode::Expander(ExpanderCode::IdAbsent).to_string(), "expander-id-absent");
        assert_eq!(DiagnosticCode::Expander(ExpanderCode::IdNotAUri).to_string(), "expander-id-not-a-uri");
        assert_eq!(
            DiagnosticCode::Expander(ExpanderCode::UriValueNotText).to_string(),
            "expander-uri-value-not-text"
        );
        assert_eq!(DiagnosticCode::Expander(ExpanderCode::ObjectNotAUri).to_string(), "expander-object-not-a-uri");
        assert_eq!(
            DiagnosticCode::Expander(ExpanderCode::EachUnresolvable).to_string(),
            "expander-each-unresolvable"
        );
        assert_eq!(DiagnosticCode::Expander(ExpanderCode::IdUnresolvable).to_string(), "expander-id-unresolvable");
        assert_eq!(
            DiagnosticCode::Expander(ExpanderCode::ScopeUnresolvable).to_string(),
            "expander-scope-unresolvable"
        );
        assert_eq!(DiagnosticCode::Expander(ExpanderCode::ScopeUnreadable).to_string(), "expander-scope-unreadable");
    }
}
