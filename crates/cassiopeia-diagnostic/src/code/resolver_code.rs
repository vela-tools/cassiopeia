use strum::{Display, EnumCount, EnumIter, EnumMessage};

/// Why the resolver, which merges every record's fragments into entities, has something to report.
#[derive(Clone, Copy, Debug, Display, EnumCount, EnumIter, EnumMessage, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[strum(serialize_all = "kebab-case")]
pub enum ResolverCode {
    /// Several records of one mapping resolved to the same entity id and disagreed on a field, so
    /// merging them into one entity kept one value and discarded the others. Each item of an `each`
    /// counts as a record of its own, so several items of one record that resolve to one id count
    /// as several.
    RecordsMerged,
    /// Entity templates of different types or data models gave the same entity id, so the entity is
    /// written as one entity of every type they declare, following every model they name (ETSI GS
    /// CIM 009 v1.9.1 clause 4.16).
    TypesJoined,
}

#[cfg(test)]
mod tests {
    use crate::code::resolver_code::ResolverCode;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_resolver_code_renders_a_kebab_case_token() {
        assert_eq!(ResolverCode::RecordsMerged.to_string(), "records-merged");
        assert_eq!(ResolverCode::TypesJoined.to_string(), "types-joined");
    }
}
