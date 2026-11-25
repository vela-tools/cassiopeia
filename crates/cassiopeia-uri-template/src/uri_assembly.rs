use crate::{encoding::encode_text, invalid_uri::InvalidUri, rendered_uri::RenderedUri};

/// A URI being assembled from the parts of a composite URI template: literal text kept verbatim,
/// inserted values encoded by the encoding rule, and values the template inserts raw.
///
/// Assembly only concatenates; what each part is, and whether a part that renders nothing makes the
/// whole URI absent, is decided by the template. [`finish`](UriAssembly::finish) validates the
/// result.
#[derive(Debug, Default)]
pub struct UriAssembly {
    /// The text assembled so far.
    text: String,
}

impl UriAssembly {
    /// Starts an empty URI.
    #[must_use]
    pub fn new() -> UriAssembly {
        UriAssembly::default()
    }

    /// Appends literal text the template wrote, which loading the mapping already checked to be
    /// URI text.
    pub fn push_literal(&mut self, literal: &str) {
        self.text.push_str(literal);
    }

    /// Appends inserted text, encoded by the encoding rule (see
    /// [`encode_text`]).
    pub fn push_encoded(&mut self, text: &str) {
        self.text.push_str(&encode_text(text));
    }

    /// Appends inserted text as it is, for a value the template inserts raw (RFC 6570's `{+var}`).
    pub fn push_raw(&mut self, text: &str) {
        self.text.push_str(text);
    }

    /// Validates the assembled text as the URI it names (see [`RenderedUri::parse`]).
    ///
    /// # Errors
    /// Returns the [`InvalidUri`] the text is refused with.
    pub fn finish(self) -> Result<RenderedUri, InvalidUri> {
        RenderedUri::parse(self.text)
    }
}

#[cfg(test)]
mod tests {
    use crate::{rendered_uri::RenderedUri, uri_assembly::UriAssembly};
    use pretty_assertions::assert_eq;
    use urn_rs::Urn;

    #[test]
    fn literal_text_and_an_encoded_value_assemble_into_a_urn() {
        let mut assembly = UriAssembly::new();
        assembly.push_literal("urn:ngsi-ld:T:");
        assembly.push_encoded("A 17/B");

        assert_eq!(assembly.finish(), Ok(RenderedUri::Urn("urn:ngsi-ld:T:A%2017%2FB".parse::<Urn>().unwrap())));
    }

    #[test]
    fn a_raw_value_keeps_its_uri_syntax() {
        let mut assembly = UriAssembly::new();
        assembly.push_literal("https://data.example.org/");
        assembly.push_raw("a/b");

        let Ok(RenderedUri::Other(uri)) = assembly.finish() else {
            panic!("an https URI renders as one");
        };
        assert_eq!(uri.as_str(), "https://data.example.org/a/b");
    }

    #[test]
    fn an_assembled_urn_equals_the_urn_the_builder_mints_from_its_parts() {
        let mut assembly = UriAssembly::new();
        assembly.push_literal("urn:ngsi-ld:WeatherObserved:");
        assembly.push_encoded("E7W");

        assert_eq!(
            assembly.finish(),
            Ok(RenderedUri::Urn(urn_rs::UrnBuilder::new("ngsi-ld", "WeatherObserved:E7W").build().unwrap()))
        );
    }
}
