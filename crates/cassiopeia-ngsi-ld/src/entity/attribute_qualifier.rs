use strum::{Display, EnumIter, IntoStaticStr};

/// A member NGSI-LD defines on an attribute to qualify its value (ETSI GS CIM 009 v1.9.1 clauses
/// 4.5.2.2, 4.5.5 and 4.22), displayed as the member is named.
#[derive(Clone, Copy, Debug, Display, EnumIter, Eq, Hash, IntoStaticStr, PartialEq)]
#[strum(serialize_all = "camelCase")]
pub enum AttributeQualifier {
    /// `datasetId`, which tells the instances of a multi-attribute apart (clause 4.5.5).
    DatasetId,
    /// `observedAt`, the instant the value was observed at.
    ObservedAt,
    /// `expiresAt`, the instant after which the value ceases to hold (clause 4.22).
    ExpiresAt,
    /// `unitCode`, the unit of a `Property`'s value.
    UnitCode,
}

#[cfg(test)]
mod tests {
    use crate::entity::{attribute_qualifier::AttributeQualifier, name::NameBuf};
    use pretty_assertions::assert_eq;
    use strum::IntoEnumIterator;

    #[test]
    fn each_qualifier_displays_as_the_member_it_is() {
        let names = AttributeQualifier::iter().map(|qualifier| qualifier.to_string()).collect::<Vec<_>>();

        assert_eq!(names, ["datasetId", "observedAt", "expiresAt", "unitCode"]);
    }

    #[test]
    fn each_qualifier_is_the_legal_name_it_converts_to() {
        for qualifier in AttributeQualifier::iter() {
            assert_eq!(NameBuf::from(qualifier), NameBuf::new(qualifier.to_string()).unwrap());
        }
    }
}
