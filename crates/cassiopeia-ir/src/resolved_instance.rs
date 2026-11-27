use crate::{attribute_content::AttributeContent, instance_index::InstanceIndex};
use getset::{CopyGetters, Getters};
use serde::{Deserialize, Serialize};

/// One instance a multi-instance attribute resolved to: the declaration it was resolved through, and
/// what it carries (ETSI GS CIM 009 v1.9.1 clause 4.5.5).
///
/// A declaration gives one instance per record, so an attribute resolved against one record holds
/// one instance per declaration, in declaration order. A declaration keyed by the `datasetId` each
/// record renders gives one instance per `datasetId` its records named, so several instances can
/// name one declaration, whose `valueType` each of them carries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, CopyGetters, Getters)]
pub struct ResolvedInstance {
    /// The declaration the instance was resolved through.
    #[getset(get_copy = "pub")]
    declaration: InstanceIndex,
    /// What the instance carries, `None` when it resolved to nothing.
    #[getset(get = "pub")]
    content: Option<AttributeContent>,
}

impl ResolvedInstance {
    /// The instance the declaration at `declaration` resolved to `content`.
    #[must_use]
    pub const fn new(declaration: InstanceIndex, content: Option<AttributeContent>) -> ResolvedInstance {
        ResolvedInstance { declaration, content }
    }

    /// The declaration and the content, taken apart.
    #[must_use]
    pub fn into_parts(self) -> (InstanceIndex, Option<AttributeContent>) {
        (self.declaration, self.content)
    }
}

#[cfg(test)]
mod tests {
    use crate::{attribute_content::AttributeContent, instance_index::InstanceIndex, resolved_instance::ResolvedInstance};
    use cassiopeia_ngsi_ld::value::types::Value;
    use pretty_assertions::assert_eq;

    #[test]
    fn an_instance_names_its_declaration_beside_what_it_carries() {
        let content = AttributeContent::Value(Value::Boolean(true));
        let instance = ResolvedInstance::new(InstanceIndex::from(1), Some(content.clone()));

        assert_eq!(instance.declaration(), InstanceIndex::from(1));
        assert_eq!(instance.content(), &Some(content.clone()));
        assert_eq!(instance.into_parts(), (InstanceIndex::from(1), Some(content)));
    }
}
