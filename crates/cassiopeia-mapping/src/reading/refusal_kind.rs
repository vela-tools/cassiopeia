use crate::reading::{required_value::RequiredValue, value_refusal::ValueRefusal};
use cassiopeia_geometry::{error::GeometryError, refusal::GeometryRefusal};
use cassiopeia_ngsi_ld::value::json_payload_error::JsonPayloadError;

/// What a refusal says is wrong with a value, the value itself left out.
///
/// Two refusals of one kind are one mistake met on two values: a report counts them together,
/// quoting the first value as its example, and apart from refusals of any other kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefusalKind {
    /// A geometry the declared type cannot hold, or one the mapping did not authorise converting.
    InadmissibleGeometry(GeometryError),
    /// A geometry with a position outside WGS 84.
    GeometryOutsideWgs84,
    /// A `JsonProperty` source that is no JSON object or array of objects.
    JsonPayload(JsonPayloadError),
    /// Text that reads as no supported spelling of a date-time.
    UnreadableTimestamp,
    /// A value that is not what the declaration requires.
    Unusable(RequiredValue),
}

/// The kind of a refusal.
// Manual because each refusal drops the value it quotes, which no derive expresses.
impl From<&ValueRefusal> for RefusalKind {
    fn from(refusal: &ValueRefusal) -> RefusalKind {
        match refusal {
            ValueRefusal::Geometry(GeometryRefusal::Inadmissible(error)) => RefusalKind::InadmissibleGeometry(*error),
            ValueRefusal::Geometry(GeometryRefusal::OutsideWgs84(_)) => RefusalKind::GeometryOutsideWgs84,
            ValueRefusal::JsonPayload(error) => RefusalKind::JsonPayload(*error),
            ValueRefusal::UnreadableTimestamp { .. } => RefusalKind::UnreadableTimestamp,
            ValueRefusal::UnusableValue { required, .. } => RefusalKind::Unusable(*required),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::reading::{refusal_kind::RefusalKind, required_value::RequiredValue, value_refusal::ValueRefusal};
    use cassiopeia_geometry::{error::GeometryError, geometry::NgsiLdGeometry, refusal::GeometryRefusal, wgs84::check_range};
    use cassiopeia_ngsi_ld::value::json_payload_error::{JsonPayloadError, JsonShape};
    use pretty_assertions::assert_eq;

    #[test]
    fn refusals_of_different_values_are_of_one_kind() {
        assert_eq!(
            RefusalKind::from(&ValueRefusal::unusable(RequiredValue::Integer, "abc")),
            RefusalKind::from(&ValueRefusal::unusable(RequiredValue::Integer, "x"))
        );
    }

    #[test]
    fn refusals_of_different_requirements_are_of_different_kinds() {
        assert_ne!(
            RefusalKind::from(&ValueRefusal::unusable(RequiredValue::Integer, "x")),
            RefusalKind::from(&ValueRefusal::unusable(RequiredValue::Boolean, "x"))
        );
    }

    #[test]
    fn each_refusal_has_its_kind() {
        let outside = check_range(&NgsiLdGeometry::Point {
            coordinates: [16.37, 91.0].into(),
        })
        .unwrap_err();
        let payload = JsonPayloadError::NotAnObject { found: JsonShape::Number };

        for (refusal, kind) in [
            (
                ValueRefusal::from(GeometryRefusal::from(GeometryError::UnclosedRing)),
                RefusalKind::InadmissibleGeometry(GeometryError::UnclosedRing),
            ),
            (ValueRefusal::from(GeometryRefusal::from(outside)), RefusalKind::GeometryOutsideWgs84),
            (ValueRefusal::from(payload), RefusalKind::JsonPayload(payload)),
            (ValueRefusal::UnreadableTimestamp { text: Box::from("noon") }, RefusalKind::UnreadableTimestamp),
            (ValueRefusal::unusable(RequiredValue::Urn, "B-12"), RefusalKind::Unusable(RequiredValue::Urn)),
        ] {
            assert_eq!(RefusalKind::from(&refusal), kind, "{refusal:?}");
        }
    }
}
