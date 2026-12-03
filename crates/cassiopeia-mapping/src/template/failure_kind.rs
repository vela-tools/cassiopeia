use crate::{
    reading::refusal_kind::RefusalKind,
    template::error::{ResolutionFailure, TemplateError},
};

/// What a template failure is, its details left out: what a report counts the failures of one
/// declaration under.
///
/// A template can fail in more than one way across a batch, such as on a field one record lacks and
/// on a value another record's reading filter refuses. The run counts each way under its own code,
/// so a report keeps an example of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FailureKind {
    /// The template could not be resolved: Tera could not render it, its value could not be decoded,
    /// or a filter Cassiopeia applies itself was given a value of a shape it cannot take or text it
    /// cannot decode.
    Unresolved,
    /// A reading filter refused the value it read.
    Refused(RefusalKind),
}

/// The kind of a template failure.
// Manual because only a refused reading carries a kind of its own, which no derive expresses.
impl From<&TemplateError> for FailureKind {
    fn from(error: &TemplateError) -> FailureKind {
        match error.failure.as_ref() {
            ResolutionFailure::Unreadable { refusal, .. } => FailureKind::Refused(RefusalKind::from(refusal)),
            ResolutionFailure::Unfit { .. }
            | ResolutionFailure::NotUtf8 { .. }
            | ResolutionFailure::MissingField { .. }
            | ResolutionFailure::NullField { .. }
            | ResolutionFailure::Render { .. }
            | ResolutionFailure::Decode { .. } => FailureKind::Unresolved,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        reading::{refusal_kind::RefusalKind, required_value::RequiredValue, value_refusal::ValueRefusal},
        template::{
            TemplateSource,
            error::{ResolutionFailure, TemplateError},
            failure_kind::FailureKind,
            filter::{not_utf8::NotUtf8, unfit_value::UnfitValue},
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_uri_template::{non_text_shape::NonTextShape, not_text::NotText};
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
    fn a_refused_reading_is_of_its_refusals_kind_and_any_other_failure_is_unresolved() {
        let refused = failing(ResolutionFailure::Unreadable {
            template: TemplateSource::new("{{ t | as_integer }}"),
            refusal: ValueRefusal::unusable(RequiredValue::Integer, "abc"),
        });
        let undecoded = failing(ResolutionFailure::Decode {
            template: TemplateSource::new("{{ t | split(pat=' ') }}"),
            source: serde_json::from_str::<serde_json::Value>("[").unwrap_err(),
        });

        assert_eq!(FailureKind::from(&refused), FailureKind::Refused(RefusalKind::Unusable(RequiredValue::Integer)));
        assert_eq!(FailureKind::from(&undecoded), FailureKind::Unresolved);
    }

    #[test]
    fn a_value_a_filter_cannot_take_is_unresolved() {
        let unfit = failing(ResolutionFailure::Unfit {
            template: TemplateSource::new("{{ v | uri_segment }}"),
            source: UnfitValue::from(NotText(NonTextShape::Object)),
        });

        assert_eq!(FailureKind::from(&unfit), FailureKind::Unresolved);
    }

    #[test]
    fn text_a_filter_cannot_decode_is_unresolved() {
        let not_utf8 = failing(ResolutionFailure::NotUtf8 {
            template: TemplateSource::new("{{ v | percent_decode }}"),
            source: NotUtf8(Box::from("%FF")),
        });

        assert_eq!(FailureKind::from(&not_utf8), FailureKind::Unresolved);
    }
}
