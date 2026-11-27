use crate::{attribute_content::AttributeContent, instance_index::InstanceIndex, resolved_instance::ResolvedInstance};
use serde::{Deserialize, Serialize};

/// What one top-level attribute declaration resolved to against a record.
///
/// An attribute that resolved to nothing is not represented at all: it is absent from
/// [`AttributeValues`](crate::entity::AttributeValues).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ResolvedAttribute {
    /// A single-instance attribute's content.
    Single(AttributeContent),
    /// A multi-instance attribute's instances, each naming the declaration it was resolved through
    /// (ETSI GS CIM 009 v1.9.1 clause 4.5.5).
    ///
    /// Entry `i` sits at the same index as its per-instance metadata, so an instance that resolved to
    /// nothing keeps its entry, carrying no content, rather than being removed: removing it would move
    /// every later instance onto the wrong `datasetId`.
    Instances(Vec<ResolvedInstance>),
}

impl ResolvedAttribute {
    /// The instances of an attribute resolved against one record: one per declaration, in
    /// declaration order, each holding what `contents` holds at its position.
    #[must_use]
    pub fn per_declaration(contents: Vec<Option<AttributeContent>>) -> ResolvedAttribute {
        ResolvedAttribute::Instances(
            contents
                .into_iter()
                .enumerate()
                .map(|(declaration, content)| ResolvedInstance::new(InstanceIndex::from(declaration), content))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        attribute_content::AttributeContent,
        instance_index::InstanceIndex,
        resolved_attribute::ResolvedAttribute,
        resolved_instance::ResolvedInstance,
    };
    use cassiopeia_ngsi_ld::value::types::Value;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_missing_instance_keeps_its_place_through_a_round_trip() {
        let resolved = ResolvedAttribute::Instances(vec![
            ResolvedInstance::new(InstanceIndex::from(0), Some(AttributeContent::Value(Value::try_from(1.0).unwrap()))),
            ResolvedInstance::new(InstanceIndex::from(1), None),
            ResolvedInstance::new(InstanceIndex::from(1), Some(AttributeContent::Value(Value::try_from(3.0).unwrap()))),
        ]);
        let decoded: ResolvedAttribute = serde_json::from_str(&serde_json::to_string(&resolved).unwrap()).unwrap();

        assert_eq!(decoded, resolved);
    }

    #[test]
    fn instances_resolved_against_one_record_name_their_declarations_in_order() {
        let content = AttributeContent::Value(Value::try_from(1.0).unwrap());

        assert_eq!(
            ResolvedAttribute::per_declaration(vec![None, Some(content.clone())]),
            ResolvedAttribute::Instances(vec![
                ResolvedInstance::new(InstanceIndex::from(0), None),
                ResolvedInstance::new(InstanceIndex::from(1), Some(content)),
            ])
        );
    }
}
