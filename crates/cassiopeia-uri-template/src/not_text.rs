use crate::non_text_shape::NonTextShape;
use thiserror::Error;

/// A value that cannot be inserted into a URI, since it is no text and no number.
///
/// A boolean, an array or an object has no text of its own a source meant as part of an
/// identifier: its JSON rendering, such as `true`, would make a URI the source never named.
#[derive(Debug, Clone, Copy, Error, PartialEq, Eq)]
#[error("{0} cannot be inserted into a URI")]
pub struct NotText(pub NonTextShape);

#[cfg(test)]
mod tests {
    use crate::{non_text_shape::NonTextShape, not_text::NotText};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_refused_insertion_names_the_shape_of_the_value() {
        assert_eq!(NotText(NonTextShape::Object).to_string(), "an object cannot be inserted into a URI");
    }
}
