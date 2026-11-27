use crate::observed_template::ObservedTemplateIndex;
use getset::CopyGetters;
use serde::{Deserialize, Serialize};

/// The position of one declaration among those whose instances a mapping tells apart by the
/// `datasetId` each record renders, in the order the mapping declares them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DatasetKeyedIndex(usize);

impl DatasetKeyedIndex {
    /// The declaration at `index`.
    #[must_use]
    pub const fn new(index: usize) -> DatasetKeyedIndex {
        DatasetKeyedIndex(index)
    }

    /// The position of the declaration.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

/// A top-level declaration whose instances are told apart by the `datasetId` each record renders,
/// rather than by the declaration itself.
///
/// ETSI GS CIM 009 v1.9.1 clause 4.5.5 identifies an attribute instance by the entity, the attribute
/// name and the `datasetId`, so a declaration whose `datasetId` is a template can give a different
/// instance from record to record. A current-state store ranks each instance a record names on its
/// own, by the declaration's own `observedAt` (clause 4.5.5.3), and the entity carries one instance
/// for every `datasetId` its records named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, CopyGetters)]
#[getset(get_copy = "pub")]
pub struct DatasetKeyedDeclaration {
    /// The position of the top-level attribute among the entity template's attributes.
    attribute: usize,
    /// The position of the declaration among the attribute's declarations: zero for an attribute
    /// declared once.
    declaration: usize,
    /// The `observedAt` template every instance the declaration gives is ranked by.
    observed_at: ObservedTemplateIndex,
}

impl DatasetKeyedDeclaration {
    /// The declaration at `declaration` among those of the top-level attribute at `attribute`, whose
    /// instances rank by the template `observed_at`.
    #[must_use]
    pub const fn new(attribute: usize, declaration: usize, observed_at: ObservedTemplateIndex) -> DatasetKeyedDeclaration {
        DatasetKeyedDeclaration {
            attribute,
            declaration,
            observed_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::dataset_keyed_declaration::DatasetKeyedIndex;
    use pretty_assertions::assert_eq;

    #[test]
    fn an_index_names_the_position_it_was_made_with() {
        assert_eq!(DatasetKeyedIndex::new(2).get(), 2);
    }

    #[test]
    fn indices_order_by_declaration_position() {
        assert!(DatasetKeyedIndex::new(0) < DatasetKeyedIndex::new(1));
    }

    #[test]
    fn an_index_survives_a_round_trip_through_its_wire_form() {
        let index = DatasetKeyedIndex::new(3);

        assert_eq!(
            serde_json::from_value::<DatasetKeyedIndex>(serde_json::to_value(index).unwrap()).unwrap(),
            index
        );
    }
}
