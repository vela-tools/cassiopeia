use crate::{
    reading::value_refusal::ValueRefusal,
    template::{
        TemplateSource,
        error::{ResolutionFailure, TemplateError},
        filter::filter_failure::FilterFailure,
    },
    template_location::TemplateLocation,
};

/// Where a template comes from: the template as the mapping document wrote it, and the declaration
/// it sits in.
///
/// A template that can fail for one record carries its origin, so that failure names the template
/// and points at the mapping document and key that declare it. Tera knows a template only by its
/// registration digest, and Cassiopeia resolves a plain reference without Tera at all, so neither
/// knows the origin by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateOrigin {
    /// The template exactly as the mapping document wrote it.
    pub source: TemplateSource,
    /// Where the template is declared.
    pub location: TemplateLocation,
}

impl TemplateOrigin {
    /// The template written as `source` at `location`.
    #[must_use]
    pub const fn new(source: TemplateSource, location: TemplateLocation) -> TemplateOrigin {
        TemplateOrigin { source, location }
    }

    /// The error for this template failing to resolve, reported against its declaration.
    #[must_use]
    pub fn fail(&self, failure: ResolutionFailure) -> TemplateError {
        TemplateError {
            // The error outlives the record and the mapping this template is borrowed from.
            location: self.location.clone(),
            failure: Box::new(failure),
        }
    }

    /// The error for a reading filter of this template refusing the value it read.
    #[must_use]
    pub fn unreadable(&self, refusal: ValueRefusal) -> TemplateError {
        self.fail(ResolutionFailure::Unreadable {
            // The failure outlives the mapping the template is borrowed from.
            template: self.source.clone(),
            refusal,
        })
    }

    /// The error for a filter Cassiopeia applies itself failing over the value it was given in this
    /// template: a refused reading as [`unreadable`](Self::unreadable) reports it, and a value of a
    /// shape the filter cannot take, or text it cannot decode, as a failure of the template.
    #[must_use]
    pub fn filter_failed(&self, failure: FilterFailure) -> TemplateError {
        match failure {
            FilterFailure::Refused(refusal) => self.unreadable(refusal),
            FilterFailure::Unfit(source) => self.fail(ResolutionFailure::Unfit {
                // The failure outlives the mapping the template is borrowed from.
                template: self.source.clone(),
                source,
            }),
            FilterFailure::NotUtf8(source) => self.fail(ResolutionFailure::NotUtf8 {
                // The failure outlives the mapping the template is borrowed from.
                template: self.source.clone(),
                source,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::{
            TemplateSource,
            engine_report::EngineReport,
            error::ResolutionFailure,
            filter::{filter_failure::FilterFailure, not_utf8::NotUtf8, unfit_value::UnfitValue},
            template_origin::TemplateOrigin,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_uri_template::{non_text_shape::NonTextShape, not_text::NotText};
    use pretty_assertions::assert_eq;
    use std::{error::Error, path::Path, sync::Arc};

    fn origin(source: &str) -> TemplateOrigin {
        TemplateOrigin::new(
            TemplateSource::new(source),
            TemplateLocation::new(Arc::from(Path::new("sensor.json5")), TemplateSite::Scope),
        )
    }

    #[test]
    fn a_failure_is_reported_against_the_templates_declaration() {
        let origin = origin("{{ a | upper }}");

        let error = origin.fail(ResolutionFailure::Render {
            template: origin.source.clone(),
            source: EngineReport::unlocated(tera::Error::message("boom")),
        });

        assert_eq!(error.location, origin.location);
        assert_eq!(
            error.to_string(),
            "The scope template in the mapping document at 'sensor.json5' could not be resolved"
        );
    }

    #[test]
    fn a_refused_reading_names_the_template_and_chains_the_refusal() {
        let error = origin("{{ t | as_integer }}").unreadable(ValueRefusal::unusable(RequiredValue::Integer, "abc"));

        assert!(matches!(
            error.failure.as_ref(),
            ResolutionFailure::Unreadable { template, refusal } if template.as_str() == "{{ t | as_integer }}" && *refusal == ValueRefusal::unusable(RequiredValue::Integer, "abc")
        ));
        let hint = error.source().expect("the failure is chained");
        assert_eq!(hint.source().expect("the refusal is chained").to_string(), "`abc` is not an integer");
    }

    #[test]
    fn a_refused_reading_a_filter_met_is_the_refused_reading() {
        let error = origin("{{ t | as_integer }}").filter_failed(FilterFailure::Refused(ValueRefusal::unusable(RequiredValue::Integer, "abc")));

        assert!(matches!(
            error.failure.as_ref(),
            ResolutionFailure::Unreadable { refusal, .. } if *refusal == ValueRefusal::unusable(RequiredValue::Integer, "abc")
        ));
    }

    #[test]
    fn a_value_uri_segment_cannot_encode_names_the_template_and_chains_its_shape() {
        let unfit = UnfitValue::from(NotText(NonTextShape::Array));
        let error = origin("{{ v | uri_segment }}").filter_failed(FilterFailure::Unfit(unfit));

        assert!(matches!(
            error.failure.as_ref(),
            ResolutionFailure::Unfit { template, source } if template.as_str() == "{{ v | uri_segment }}" && *source == unfit
        ));
        let hint = error.source().expect("the failure is chained");
        assert_eq!(
            hint.source().expect("the shape is chained").to_string(),
            "an array cannot be inserted into a URI"
        );
    }

    #[test]
    fn text_percent_decode_cannot_decode_names_the_template_and_chains_the_text() {
        let error = origin("{{ v | percent_decode }}").filter_failed(FilterFailure::NotUtf8(NotUtf8(Box::from("%FF"))));

        assert!(matches!(
            error.failure.as_ref(),
            ResolutionFailure::NotUtf8 { template, source } if template.as_str() == "{{ v | percent_decode }}" && source.0.as_ref() == "%FF"
        ));
        let hint = error.source().expect("the failure is chained");
        assert_eq!(hint.to_string(), "`{{ v | percent_decode }}` could not decode the value it was given");
        assert_eq!(
            hint.source().expect("the text is chained").to_string(),
            "`%FF` decodes to bytes that are no UTF-8"
        );
    }
}
