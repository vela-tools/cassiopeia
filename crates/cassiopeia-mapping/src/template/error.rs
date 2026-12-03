use crate::{
    reading::value_refusal::ValueRefusal,
    template::{
        TemplateSource,
        engine_report::EngineReport,
        field_path::FieldPath,
        filter::{not_utf8::NotUtf8, unfit_value::UnfitValue},
    },
    template_location::TemplateLocation,
};
use std::result;
use thiserror::Error;

/// A compiled template that failed to resolve against one source record.
///
/// It renders as the headline of the failure, naming the template's declaration and mapping
/// document; the [`ResolutionFailure`] it chains names the template as written and says what to
/// change, and chains Tera's own report in turn.
#[derive(Debug, Error)]
#[error("The {location} could not be resolved")]
pub struct TemplateError {
    /// Where the failing template is declared.
    pub location: TemplateLocation,
    /// Why it failed, boxed so a `Result` carrying the error stays small on the per-record path.
    #[source]
    pub failure: Box<ResolutionFailure>,
}

/// Why a compiled template failed to resolve against one source record.
#[derive(Debug, Error)]
pub enum ResolutionFailure {
    /// Tera failed on a field the record does not have.
    #[error(
        "`{template}` reads `{field}`, which this record does not have: guard it with `{{% if {field} %}}…{{% endif %}}` or default it with `{field} | default(value=…)`"
    )]
    MissingField {
        /// The template exactly as the mapping document wrote it.
        template: TemplateSource,
        /// The field the template reads that the record lacks.
        field: FieldPath,
        /// Tera's report.
        #[source]
        source: EngineReport,
    },

    /// Tera failed on a field that is null in the record.
    #[error(
        "`{template}` reads `{field}`, which is null in this record: guard it with `{{% if {field} %}}…{{% endif %}}` or default it with `{field} | default(value=…, boolean=true)`"
    )]
    NullField {
        /// The template exactly as the mapping document wrote it.
        template: TemplateSource,
        /// The field the template reads that is null in the record.
        field: FieldPath,
        /// Tera's report.
        #[source]
        source: EngineReport,
    },

    /// Tera failed to render the template for any other reason.
    #[error("`{template}` failed to render")]
    Render {
        /// The template exactly as the mapping document wrote it.
        template: TemplateSource,
        /// Tera's report.
        #[source]
        source: EngineReport,
    },

    /// A reading filter, such as `as_number`, refused the value it read, as the transformation it
    /// reads like refuses that value.
    ///
    /// This is a failure of the template, which costs what any template failure costs where the
    /// template sits, but it is the value that is wrong rather than the template: the run counts it
    /// under the reader's code, as it counts the transformation's refusal.
    #[error("`{template}` could not read the value it was given")]
    Unreadable {
        /// The template exactly as the mapping document wrote it.
        template: TemplateSource,
        /// What the reading filter could not use, quoting the value.
        #[source]
        refusal: ValueRefusal,
    },

    /// A filter Cassiopeia applies itself was given a value of a shape it cannot take: `uri_segment`
    /// one that is no text and no number, `language_map` a number or a boolean, or `percent_decode`
    /// anything but text.
    ///
    /// Unlike a refused reading, this is a failure of the template, counted as any other.
    #[error("`{template}` could not take the value it was given")]
    Unfit {
        /// The template exactly as the mapping document wrote it.
        template: TemplateSource,
        /// What the filter could not take, naming the value's shape.
        #[source]
        source: UnfitValue,
    },

    /// `percent_decode` was given text whose decoded bytes are no UTF-8.
    ///
    /// Like a value of a shape a filter cannot take, this is a failure of the template, counted as
    /// any other.
    #[error("`{template}` could not decode the value it was given")]
    NotUtf8 {
        /// The template exactly as the mapping document wrote it.
        template: TemplateSource,
        /// The text that would not decode, quoted back.
        #[source]
        source: NotUtf8,
    },

    /// A template whose output is one expression rendered text that is not the JSON encoding of a
    /// value, which means the encoding filter it was registered with did not produce its output.
    #[error("`{template}` did not render its value as JSON")]
    Decode {
        /// The template exactly as the mapping document wrote it.
        template: TemplateSource,
        /// The parse failure of the rendered text.
        #[source]
        source: serde_json::Error,
    },
}

impl TemplateError {
    /// The text a time filter of the template, such as `as_datetime`, could not read as a time, when
    /// that is what failed the template.
    ///
    /// A template whose value is a qualifier's time fails over such text the way the qualifier's
    /// text does when it is no time: the place the template sits loses the time, not more.
    #[must_use]
    pub fn unreadable_time(&self) -> Option<&str> {
        match self.failure.as_ref() {
            ResolutionFailure::Unreadable {
                refusal: ValueRefusal::UnreadableTimestamp { text },
                ..
            } => Some(text),
            ResolutionFailure::Unreadable { .. }
            | ResolutionFailure::Unfit { .. }
            | ResolutionFailure::NotUtf8 { .. }
            | ResolutionFailure::MissingField { .. }
            | ResolutionFailure::NullField { .. }
            | ResolutionFailure::Render { .. }
            | ResolutionFailure::Decode { .. } => None,
        }
    }
}

/// The result type used throughout template evaluation.
pub type Result<T, E = TemplateError> = result::Result<T, E>;

#[cfg(test)]
mod tests {
    use crate::{
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::{
            TemplateSource,
            engine_report::EngineReport,
            error::{ResolutionFailure, TemplateError},
            field_path::FieldPath,
            filter::{not_utf8::NotUtf8, unfit_value::UnfitValue},
            template_namespaces::TemplateNamespaces,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
    use cassiopeia_uri_template::{non_text_shape::NonTextShape, not_text::NotText};
    use pretty_assertions::assert_eq;
    use std::{error::Error, path::Path, sync::Arc};

    fn location() -> TemplateLocation {
        TemplateLocation::new(
            Arc::from(Path::new("sensor.json5")),
            TemplateSite::Attribute(AttributePath::top_level(NameBuf::new("codes").unwrap())),
        )
    }

    fn report(message: &str) -> EngineReport {
        EngineReport::unlocated(tera::Error::message(message))
    }

    #[test]
    fn a_failure_is_headlined_by_its_location_and_chains_the_hint_then_teras_report() {
        let error = TemplateError {
            location: location(),
            failure: Box::new(ResolutionFailure::NullField {
                template: TemplateSource::new("{{ code | split(pat=' ') }}"),
                field: FieldPath::new("code", TemplateNamespaces::V4),
                source: report("Invalid type for the value, expected `&str` but got `none`"),
            }),
        };

        assert_eq!(
            error.to_string(),
            "The attribute `codes` template in the mapping document at 'sensor.json5' could not be resolved"
        );
        let hint = error.source().expect("the hint is chained");
        assert_eq!(
            hint.to_string(),
            "`{{ code | split(pat=' ') }}` reads `code`, which is null in this record: guard it with `{% if code %}…{% endif %}` or default it with `code | default(value=…, boolean=true)`"
        );
        assert_eq!(
            hint.source().expect("the engine report is chained").to_string(),
            "Tera: Invalid type for the value, expected `&str` but got `none`"
        );
    }

    #[test]
    fn a_missing_field_is_named_with_a_guard_and_a_default() {
        let failure = ResolutionFailure::MissingField {
            template: TemplateSource::new("{{ n + 1 }}"),
            field: FieldPath::new("n", TemplateNamespaces::V4),
            source: report("`+` requires both operands to be numbers, found `undefined` and `i64`"),
        };

        assert_eq!(
            failure.to_string(),
            "`{{ n + 1 }}` reads `n`, which this record does not have: guard it with `{% if n %}…{% endif %}` or default it with `n | default(value=…)`"
        );
    }

    #[test]
    fn any_other_render_failure_names_the_template() {
        let failure = ResolutionFailure::Render {
            template: TemplateSource::new("{{ t | int }}"),
            source: report("boom"),
        };

        assert_eq!(failure.to_string(), "`{{ t | int }}` failed to render");
        assert_eq!(failure.source().unwrap().to_string(), "Tera: boom");
    }

    #[test]
    fn a_decode_failure_names_the_template_and_chains_the_parse_failure() {
        let failure = ResolutionFailure::Decode {
            template: TemplateSource::new("{{ x | split(pat=' ') }}"),
            source: serde_json::from_str::<serde_json::Value>("[\"BS\", ").unwrap_err(),
        };

        assert_eq!(failure.to_string(), "`{{ x | split(pat=' ') }}` did not render its value as JSON");
        assert!(failure.source().is_some());
    }

    #[test]
    fn a_refused_reading_names_the_template_and_chains_the_value_it_refused() {
        let failure = ResolutionFailure::Unreadable {
            template: TemplateSource::new("{{ t | as_integer }}"),
            refusal: ValueRefusal::unusable(RequiredValue::Integer, "abc"),
        };

        assert_eq!(failure.to_string(), "`{{ t | as_integer }}` could not read the value it was given");
        assert_eq!(failure.source().unwrap().to_string(), "`abc` is not an integer");
    }

    #[test]
    fn an_unfit_value_names_the_template_and_chains_its_shape() {
        let failure = ResolutionFailure::Unfit {
            template: TemplateSource::new("{{ v | uri_segment }}"),
            source: UnfitValue::from(NotText(NonTextShape::Boolean)),
        };

        assert_eq!(failure.to_string(), "`{{ v | uri_segment }}` could not take the value it was given");
        assert_eq!(failure.source().unwrap().to_string(), "a boolean cannot be inserted into a URI");
    }

    #[test]
    fn text_that_decodes_to_no_utf_8_names_the_template_and_chains_the_text() {
        let failure = ResolutionFailure::NotUtf8 {
            template: TemplateSource::new("{{ v | percent_decode }}"),
            source: NotUtf8(Box::from("%FF")),
        };

        assert_eq!(failure.to_string(), "`{{ v | percent_decode }}` could not decode the value it was given");
        assert_eq!(failure.source().unwrap().to_string(), "`%FF` decodes to bytes that are no UTF-8");
    }

    #[test]
    fn only_a_time_a_filter_could_not_read_is_an_unreadable_time() {
        let failed = |refusal| TemplateError {
            location: TemplateLocation::new(Arc::from(Path::new("sensor.json5")), TemplateSite::EntityName),
            failure: Box::new(ResolutionFailure::Unreadable {
                template: TemplateSource::new("{{ t | as_datetime }}"),
                refusal,
            }),
        };

        assert_eq!(
            failed(ValueRefusal::UnreadableTimestamp { text: Box::from("soon") }).unreadable_time(),
            Some("soon")
        );
        assert_eq!(failed(ValueRefusal::unusable(RequiredValue::Integer, "abc")).unreadable_time(), None);
    }
}
