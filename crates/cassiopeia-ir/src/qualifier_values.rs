use crate::dataset_id_value::DatasetIdValue;
use cassiopeia_ngsi_ld::value::types::Value;
use getset::Getters;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

/// The qualifiers resolved for one attribute (ETSI GS CIM 009 v1.9.1 clauses 4.5.2.2, 4.5.5 and
/// 4.22), each the value its declaration read, when it read one.
///
/// They are typed fields rather than named sub-attributes, so the stage that writes them reads each
/// by what it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Getters, TypedBuilder)]
#[getset(get = "pub")]
pub struct QualifierValues {
    /// The `datasetId`, which tells the instances of a multi-attribute apart.
    #[builder(default)]
    dataset_id: Option<DatasetIdValue>,
    /// The `observedAt`, the instant the value was observed at.
    #[builder(default)]
    observed_at: Option<Value>,
    /// The `expiresAt`, the instant after which the value ceases to hold.
    #[builder(default)]
    expires_at: Option<Value>,
    /// The `unitCode` of a `Property`'s value.
    #[builder(default)]
    unit_code: Option<Value>,
}

impl QualifierValues {
    /// Whether no qualifier read a value.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.dataset_id.is_none() && self.observed_at.is_none() && self.expires_at.is_none() && self.unit_code.is_none()
    }
}

#[cfg(test)]
mod tests {
    use crate::qualifier_values::QualifierValues;
    use cassiopeia_ngsi_ld::value::types::Value;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn qualifiers_with_no_value_are_empty_and_one_value_makes_them_not() {
        assert!(QualifierValues::default().is_empty());
        let unit = QualifierValues::builder().unit_code(Some(Value::try_from(json!("CEL")).unwrap())).build();

        assert!(!unit.is_empty());
        assert_eq!(unit.unit_code(), &Some(Value::try_from(json!("CEL")).unwrap()));
    }
}
