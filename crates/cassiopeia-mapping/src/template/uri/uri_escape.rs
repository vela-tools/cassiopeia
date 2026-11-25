//! The escape the engine applies to every expression of a URI template it renders whole.

use cassiopeia_uri_template::encoding::encode_text;
use std::io::{Result, Write};
use tera::Tera;

/// The suffix of the name every URI template the engine renders whole is registered under, which
/// turns its escaping on.
pub(crate) const URI_SUFFIX: &str = ".uri";

/// Escapes the engine applies to the output of every expression of a URI template, except one
/// marked `safe`: the encoding rule (see [`encode_text`]).
fn write_encoded(text: &str, output: &mut dyn Write) -> Result<()> {
    output.write_all(encode_text(text).as_bytes())
}

/// Turns escaping on for the templates registered under [`URI_SUFFIX`] alone, and makes the
/// encoding rule their escape.
///
/// No other template is registered under that suffix, so every other template renders unescaped,
/// as it always has.
pub(crate) fn install(tera: &mut Tera) {
    tera.autoescape_on([URI_SUFFIX]);
    tera.set_escape_fn(write_encoded);
}
