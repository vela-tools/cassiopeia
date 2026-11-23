use crate::stages::{
    coded_error::CodedError,
    out_of_range_geometry_report::OUT_OF_RANGE_CODE,
    refused_json_payload_report::REFUSED_PAYLOAD_CODE,
    unreadable_timestamp_report,
    unusable_value_report,
};
use cassiopeia_diagnostic::code::diagnostic_code::DiagnosticCode;
use cassiopeia_mapping::{
    reading::refusal_kind::RefusalKind,
    template::{error::TemplateError, failure_kind::FailureKind},
};
use cassiopeia_unreadable_timestamps::timestamp_loss::TimestampLoss;

/// The code a refusal of `kind` is published under: the code the run counts the same refusal under
/// when a declaration's transformation refuses the value, so a value reads the same wrong whether a
/// transformation or a reading filter met it.
pub(crate) fn refusal_code(kind: RefusalKind) -> DiagnosticCode {
    match kind {
        RefusalKind::InadmissibleGeometry(error) => DiagnosticCode::Geometry(error.code()),
        RefusalKind::GeometryOutsideWgs84 => OUT_OF_RANGE_CODE,
        RefusalKind::JsonPayload(_) => REFUSED_PAYLOAD_CODE,
        RefusalKind::UnreadableTimestamp => unreadable_timestamp_report::code(TimestampLoss::AttributeValue),
        RefusalKind::Unusable(required) => unusable_value_report::code(required),
    }
}

/// The code a template failure is published under in place of the code of the place the template
/// sits, or `None` when the place's own code stands.
///
/// A reading filter that refuses its value fails its template, which costs what any template
/// failure costs there, but it is the value that is wrong, so the run counts it under the reader's
/// code (see [`refusal_code`]), wherever the template sits. Every other failure is the template's,
/// counted under the place's code.
pub(crate) fn reading_code(error: &TemplateError) -> Option<DiagnosticCode> {
    match FailureKind::from(error) {
        FailureKind::Refused(kind) => Some(refusal_code(kind)),
        FailureKind::Unresolved => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::stages::refusal_code::{reading_code, refusal_code};
    use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode, geometry_code::GeometryCode};
    use cassiopeia_geometry::{error::GeometryError, geometry::NgsiLdGeometry, refusal::GeometryRefusal, wgs84::check_range};
    use cassiopeia_mapping::{
        reading::{refusal_kind::RefusalKind, required_value::RequiredValue, value_refusal::ValueRefusal},
        template::{
            TemplateSource,
            error::{ResolutionFailure, TemplateError},
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::value::json_payload_error::{JsonPayloadError, JsonShape};
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    /// A template failing for `failure`.
    fn failing(failure: ResolutionFailure) -> TemplateError {
        TemplateError {
            location: TemplateLocation::new(Arc::from(Path::new("sensor.json5")), TemplateSite::EntityName),
            failure: Box::new(failure),
        }
    }

    #[test]
    fn a_value_is_counted_under_the_code_its_transformation_refuses_it_under() {
        for (required, code) in [
            (RequiredValue::Integer, ExtractorCode::NumberUnreadable),
            (RequiredValue::Float, ExtractorCode::NumberUnreadable),
            (RequiredValue::Boolean, ExtractorCode::BooleanUnreadable),
            (RequiredValue::Json, ExtractorCode::JsonTextUnreadable),
            (RequiredValue::JsonObject, ExtractorCode::ObjectMisshapen),
            (RequiredValue::Iri, ExtractorCode::IriUnreadable),
            (RequiredValue::Urn, ExtractorCode::UrnUnreadable),
            (RequiredValue::Geometry, ExtractorCode::GeometryUnreadable),
            (RequiredValue::NonNull, ExtractorCode::ValueOnlyNull),
        ] {
            assert_eq!(
                refusal_code(RefusalKind::from(&ValueRefusal::unusable(required, "x"))),
                DiagnosticCode::Extractor(code),
                "{required}"
            );
        }
    }

    #[test]
    fn a_geometry_a_timestamp_and_a_payload_are_counted_under_their_own_codes() {
        let position = check_range(&NgsiLdGeometry::Point {
            coordinates: [16.37, 91.0].into(),
        })
        .unwrap_err();

        assert_eq!(
            refusal_code(RefusalKind::from(&ValueRefusal::from(GeometryRefusal::from(GeometryError::UnclosedRing)))),
            DiagnosticCode::Geometry(GeometryCode::UnclosedRing)
        );
        assert_eq!(
            refusal_code(RefusalKind::from(&ValueRefusal::from(GeometryRefusal::from(position)))),
            DiagnosticCode::Geometry(GeometryCode::CoordinatesOutOfRange)
        );
        assert_eq!(
            refusal_code(RefusalKind::from(&ValueRefusal::UnreadableTimestamp { text: Box::from("noon") })),
            DiagnosticCode::Extractor(ExtractorCode::TimestampUnreadable)
        );
        assert_eq!(
            refusal_code(RefusalKind::from(&ValueRefusal::from(JsonPayloadError::NotAnObject {
                found: JsonShape::Number
            }))),
            DiagnosticCode::Extractor(ExtractorCode::JsonPayloadMisshapen)
        );
    }

    #[test]
    fn only_a_refused_reading_replaces_the_code_of_the_place_a_template_sits() {
        let refused = failing(ResolutionFailure::Unreadable {
            template: TemplateSource::new("{{ t | as_integer }}"),
            refusal: ValueRefusal::unusable(RequiredValue::Integer, "abc"),
        });
        let decoded = failing(ResolutionFailure::Decode {
            template: TemplateSource::new("{{ t | split(pat=' ') }}"),
            source: serde_json::from_str::<serde_json::Value>("[").unwrap_err(),
        });

        assert_eq!(reading_code(&refused), Some(DiagnosticCode::Extractor(ExtractorCode::NumberUnreadable)));
        assert_eq!(reading_code(&decoded), None);
    }
}
