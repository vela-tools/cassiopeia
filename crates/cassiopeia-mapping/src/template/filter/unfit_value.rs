use cassiopeia_uri_template::{non_text_shape::NonTextShape, not_text::NotText};
use thiserror::Error;

/// A value of a shape a filter Cassiopeia applies itself cannot take, which fails the template the
/// filter runs in as any other failure of the template does.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum UnfitValue {
    /// `uri_segment` was given a value that is no text and no number, which a URI template refuses
    /// to insert.
    #[error(transparent)]
    NotUriText(#[from] NotText),
    /// `language_map` was given a number or a boolean, which is neither a text, a list of localized
    /// texts nor a language map.
    #[error("{0} is no text, list of localized texts or language map")]
    NotLocalizable(NonTextShape),
    /// `percent_decode` was given a number, a boolean, an array or an object, none of which is text
    /// it could decode.
    #[error("{0} is no text to percent-decode")]
    NotTextToDecode(NonTextShape),
}

impl UnfitValue {
    /// The shape of the value the filter could not take.
    #[must_use]
    pub const fn shape(self) -> NonTextShape {
        match self {
            UnfitValue::NotUriText(NotText(shape)) | UnfitValue::NotLocalizable(shape) | UnfitValue::NotTextToDecode(shape) => shape,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::template::filter::unfit_value::UnfitValue;
    use cassiopeia_uri_template::{non_text_shape::NonTextShape, not_text::NotText};
    use pretty_assertions::assert_eq;

    #[test]
    fn an_unfit_value_reads_as_what_its_filter_could_not_take() {
        assert_eq!(
            UnfitValue::from(NotText(NonTextShape::Boolean)).to_string(),
            "a boolean cannot be inserted into a URI"
        );
        assert_eq!(
            UnfitValue::NotLocalizable(NonTextShape::Number).to_string(),
            "a number is no text, list of localized texts or language map"
        );
        assert_eq!(
            UnfitValue::NotTextToDecode(NonTextShape::Object).to_string(),
            "an object is no text to percent-decode"
        );
    }

    #[test]
    fn an_unfit_value_names_the_shape_it_was_given() {
        assert_eq!(UnfitValue::from(NotText(NonTextShape::Array)).shape(), NonTextShape::Array);
        assert_eq!(UnfitValue::NotLocalizable(NonTextShape::Boolean).shape(), NonTextShape::Boolean);
        assert_eq!(UnfitValue::NotTextToDecode(NonTextShape::Number).shape(), NonTextShape::Number);
    }
}
