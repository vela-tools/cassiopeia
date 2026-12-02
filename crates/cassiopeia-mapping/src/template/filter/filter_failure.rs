use crate::reading::value_refusal::ValueRefusal;
use cassiopeia_uri_template::not_text::NotText;
use thiserror::Error;

/// Why a filter Cassiopeia applies itself (see
/// [`DirectFilter`](crate::template::filter::direct_filter::DirectFilter)) gives no value for the
/// value it was given.
///
/// Either fails the template the filter runs in. The two are kept apart because the run counts them
/// apart: a refused reading under the code of the reader that refused it, and any other failure as
/// the failure of the template.
#[derive(Clone, Debug, Error, PartialEq)]
pub enum FilterFailure {
    /// A reading filter refused the value, as the transformation it reads like refuses it.
    #[error(transparent)]
    Refused(#[from] ValueRefusal),
    /// `uri_segment` was given a value that is no text and no number, which a URI template refuses
    /// to insert.
    #[error(transparent)]
    NotText(#[from] NotText),
}

#[cfg(test)]
mod tests {
    use crate::{
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::filter::filter_failure::FilterFailure,
    };
    use cassiopeia_uri_template::{non_text_shape::NonTextShape, not_text::NotText};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_refusal_and_a_value_that_is_no_text_convert_into_their_failures() {
        let refusal = ValueRefusal::unusable(RequiredValue::Integer, "abc");

        assert_eq!(FilterFailure::from(refusal.clone()), FilterFailure::Refused(refusal));
        assert_eq!(
            FilterFailure::from(NotText(NonTextShape::Array)),
            FilterFailure::NotText(NotText(NonTextShape::Array))
        );
    }

    #[test]
    fn a_failure_reads_as_what_it_holds() {
        assert_eq!(
            FilterFailure::from(ValueRefusal::unusable(RequiredValue::Integer, "abc")).to_string(),
            "`abc` is not an integer"
        );
        assert_eq!(
            FilterFailure::from(NotText(NonTextShape::Boolean)).to_string(),
            "a boolean cannot be inserted into a URI"
        );
    }
}
