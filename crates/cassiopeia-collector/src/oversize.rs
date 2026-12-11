use derive_more::Display;
use thiserror::Error;

/// What showed a response body to be larger than the most an input may read.
#[derive(Clone, Copy, Debug, Display, PartialEq, Eq)]
pub enum Oversize {
    /// The answer's `Content-Length` (RFC 9110 section 8.6) declares more bytes than the maximum,
    /// so no byte of the body was read.
    #[display("it declares a Content-Length of {_0} bytes")]
    Declared(u64),
    /// The answer declared no length, as a chunked body (RFC 9112 section 7.1) or one that ends where
    /// the connection closes does not, and its bytes, counted as they arrived, went on past the
    /// maximum, this many bytes.
    #[display("it went on past {_0} bytes")]
    Counted(u64),
}

/// What raises the maximum a body is read to, the second line of a failure for a body too large.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
#[error("An input's `maxBodySize` raises the maximum for every response read for its `source`, as in `maxBodySize: \"8GiB\"`")]
pub struct RaiseMaximum;

#[cfg(test)]
mod tests {
    use crate::oversize::{Oversize, RaiseMaximum};
    use pretty_assertions::assert_eq;

    #[test]
    fn an_oversize_says_what_showed_it() {
        assert_eq!(
            Oversize::Declared(5_368_709_120).to_string(),
            "it declares a Content-Length of 5368709120 bytes"
        );
        assert_eq!(Oversize::Counted(4_294_967_296).to_string(), "it went on past 4294967296 bytes");
    }

    #[test]
    fn the_advice_names_the_setting_that_raises_the_maximum() {
        assert!(RaiseMaximum.to_string().contains("`maxBodySize` raises the maximum"));
    }
}
