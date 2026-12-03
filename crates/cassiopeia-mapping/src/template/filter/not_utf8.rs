use thiserror::Error;

/// Text whose percent-encoded bytes, once decoded, are no UTF-8, which `percent_decode` cannot turn
/// back into text, as `%FF` is.
///
/// It holds the text as the filter was given it, quoted back so a mapping author can find it in the
/// source.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
#[error("`{0}` decodes to bytes that are no UTF-8")]
pub struct NotUtf8(pub Box<str>);

#[cfg(test)]
mod tests {
    use crate::template::filter::not_utf8::NotUtf8;
    use pretty_assertions::assert_eq;

    #[test]
    fn text_that_decodes_to_no_utf_8_is_quoted_back() {
        assert_eq!(NotUtf8(Box::from("Sensor%FF")).to_string(), "`Sensor%FF` decodes to bytes that are no UTF-8");
    }
}
