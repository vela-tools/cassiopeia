/// How each item of an `each` list is bound to the templates of the entity, or element, produced
/// for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemBinding {
    /// Each item replaces the record as a single-column positional record, `{"0": item}`, so the
    /// templates read it as `{{ this[0] }}` and as the record whole, as a mapping format v4
    /// `syntheticEntity` on a `ListRelationship` reads each token of its source.
    ///
    /// Exists for mapping format v4 only, and is removed with it.
    PositionalRecord,
    /// Each item is bound as the `item` namespace, beside the record, which every template still
    /// reads whole as `this`.
    Namespace,
}
