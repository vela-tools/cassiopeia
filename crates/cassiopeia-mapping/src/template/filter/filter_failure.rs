use crate::{
    reading::value_refusal::ValueRefusal,
    template::filter::{not_utf8::NotUtf8, unfit_value::UnfitValue},
};
use thiserror::Error;

/// Why a filter Cassiopeia applies itself, as a plain reference applies it (see
/// [`ReferenceFilter`](crate::template::reference_filter::ReferenceFilter)), gives no value for the
/// value it was given.
///
/// Each fails the template the filter runs in. They are kept apart because the run counts and words
/// them apart: a refused reading under the code of the reader that refused it, and a value of a shape
/// the filter cannot take, or text it cannot decode, as the failure of the template.
#[derive(Clone, Debug, Error, PartialEq)]
pub enum FilterFailure {
    /// A reading filter refused the value, as the transformation it reads like refuses it.
    #[error(transparent)]
    Refused(#[from] ValueRefusal),
    /// The filter cannot take a value of this shape: `uri_segment` one that is no text,
    /// `language_map` a number or a boolean, or `percent_decode` anything but text.
    #[error(transparent)]
    Unfit(#[from] UnfitValue),
    /// `percent_decode` was given text whose decoded bytes are no UTF-8.
    #[error(transparent)]
    NotUtf8(#[from] NotUtf8),
}

#[cfg(test)]
mod tests {
    use crate::{
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::filter::{filter_failure::FilterFailure, not_utf8::NotUtf8, unfit_value::UnfitValue},
    };
    use cassiopeia_uri_template::{non_text_shape::NonTextShape, not_text::NotText};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_refusal_an_unfit_value_and_undecodable_text_convert_into_their_failures() {
        let refusal = ValueRefusal::unusable(RequiredValue::Integer, "abc");
        let unfit = UnfitValue::from(NotText(NonTextShape::Array));
        let not_utf8 = NotUtf8(Box::from("%FF"));

        assert_eq!(FilterFailure::from(refusal.clone()), FilterFailure::Refused(refusal));
        assert_eq!(FilterFailure::from(unfit), FilterFailure::Unfit(unfit));
        assert_eq!(FilterFailure::from(not_utf8.clone()), FilterFailure::NotUtf8(not_utf8));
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
        assert_eq!(
            FilterFailure::from(NotUtf8(Box::from("%FF"))).to_string(),
            "`%FF` decodes to bytes that are no UTF-8"
        );
    }
}
