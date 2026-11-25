use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
use strum::Display;

/// The table of ETSI GS CIM 009 v1.9.1 that lists the members of one attribute type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display)]
pub enum SpecificationTable {
    /// The members of a `Property`.
    #[strum(to_string = "ETSI GS CIM 009 v1.9.1 Table 5.2.5-1")]
    Property,
    /// The members of a `Relationship`.
    #[strum(to_string = "ETSI GS CIM 009 v1.9.1 Table 5.2.6-1")]
    Relationship,
    /// The members of a `GeoProperty`.
    #[strum(to_string = "ETSI GS CIM 009 v1.9.1 Table 5.2.7-1")]
    GeoProperty,
    /// The members of a `LanguageProperty`.
    #[strum(to_string = "ETSI GS CIM 009 v1.9.1 Table 5.2.32-1")]
    LanguageProperty,
    /// The members of a `VocabProperty`.
    #[strum(to_string = "ETSI GS CIM 009 v1.9.1 Table 5.2.35-1")]
    VocabProperty,
    /// The members of a `ListProperty`.
    #[strum(to_string = "ETSI GS CIM 009 v1.9.1 Table 5.2.36-1")]
    ListProperty,
    /// The members of a `ListRelationship`.
    #[strum(to_string = "ETSI GS CIM 009 v1.9.1 Table 5.2.37-1")]
    ListRelationship,
    /// The members of a `JsonProperty`.
    #[strum(to_string = "ETSI GS CIM 009 v1.9.1 Table 5.2.38-1")]
    JsonProperty,
}

// Manual because each attribute type is listed by its own table, which no derive maps across types.
impl From<NgsiLdAttributeKind> for SpecificationTable {
    fn from(kind: NgsiLdAttributeKind) -> SpecificationTable {
        match kind {
            NgsiLdAttributeKind::Property => SpecificationTable::Property,
            NgsiLdAttributeKind::Relationship => SpecificationTable::Relationship,
            NgsiLdAttributeKind::GeoProperty => SpecificationTable::GeoProperty,
            NgsiLdAttributeKind::LanguageProperty => SpecificationTable::LanguageProperty,
            NgsiLdAttributeKind::VocabProperty => SpecificationTable::VocabProperty,
            NgsiLdAttributeKind::ListProperty => SpecificationTable::ListProperty,
            NgsiLdAttributeKind::ListRelationship => SpecificationTable::ListRelationship,
            NgsiLdAttributeKind::JsonProperty => SpecificationTable::JsonProperty,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::refusal::specification_table::SpecificationTable;
    use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
    use pretty_assertions::assert_eq;
    use strum::IntoEnumIterator;

    #[test]
    fn every_attribute_type_names_the_table_of_its_members() {
        let tables = NgsiLdAttributeKind::iter()
            .map(|kind| (kind.to_string(), SpecificationTable::from(kind).to_string()))
            .collect::<Vec<_>>();

        assert_eq!(
            tables,
            [
                ("Property", "ETSI GS CIM 009 v1.9.1 Table 5.2.5-1"),
                ("Relationship", "ETSI GS CIM 009 v1.9.1 Table 5.2.6-1"),
                ("GeoProperty", "ETSI GS CIM 009 v1.9.1 Table 5.2.7-1"),
                ("ListRelationship", "ETSI GS CIM 009 v1.9.1 Table 5.2.37-1"),
                ("LanguageProperty", "ETSI GS CIM 009 v1.9.1 Table 5.2.32-1"),
                ("VocabProperty", "ETSI GS CIM 009 v1.9.1 Table 5.2.35-1"),
                ("ListProperty", "ETSI GS CIM 009 v1.9.1 Table 5.2.36-1"),
                ("JsonProperty", "ETSI GS CIM 009 v1.9.1 Table 5.2.38-1"),
            ]
            .map(|(kind, table)| (kind.to_owned(), table.to_owned()))
        );
    }
}
