use crate::{reading::value_refusal::ValueRefusal, template::filter::unfit_value::UnfitValue};
use thiserror::Error;

/// Why a filter Cassiopeia applies itself, as a plain reference applies it (see
/// [`ReferenceFilter`](crate::template::reference_filter::ReferenceFilter)), gives no value for the
/// value it was given.
///
/// Either fails the template the filter runs in. The two are kept apart because the run counts them
/// apart: a refused reading under the code of the reader that refused it, and a value of a shape the
/// filter cannot take as the failure of the template.
#[derive(Clone, Debug, Error, PartialEq)]
pub enum FilterFailure {
    /// A reading filter refused the value, as the transformation it reads like refuses it.
    #[error(transparent)]
    Refused(#[from] ValueRefusal),
    /// The filter cannot take a value of this shape: `uri_segment` one that is no text, or
    /// `language_map` a number or a boolean.
    #[error(transparent)]
    Unfit(#[from] UnfitValue),
}

#[cfg(test)]
mod tests {
    use crate::{
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::filter::{filter_failure::FilterFailure, unfit_value::UnfitValue},
    };
    use cassiopeia_uri_template::{non_text_shape::NonTextShape, not_text::NotText};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_refusal_and_an_unfit_value_convert_into_their_failures() {
        let refusal = ValueRefusal::unusable(RequiredValue::Integer, "abc");
        let unfit = UnfitValue::from(NotText(NonTextShape::Array));

        assert_eq!(FilterFailure::from(refusal.clone()), FilterFailure::Refused(refusal));
        assert_eq!(FilterFailure::from(unfit), FilterFailure::Unfit(unfit));
    }

    #[test]
    fn a_failure_reads_as_what_it_holds() {
        assert_eq!(
            FilterFailure::from(ValueRefusal::unusable(RequiredValue::Integer, "abc")).to_string(),
            "`abc` is not an integer"
        );
        assert_eq!(
            FilterFailure::from(UnfitValue::NotLocalizable(NonTextShape::Boolean)).to_string(),
            "a boolean is no text, list of localized texts or language map"
        );
    }
}
