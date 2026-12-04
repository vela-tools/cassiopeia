use mediatype::{MediaType, Name, names::APPLICATION};

/// The media type a snapshot is profiled as: JSON Lines, under the name its tooling registers.
pub(crate) const NDJSON: MediaType<'static> = MediaType::new(APPLICATION, Name::new_unchecked("x-ndjson"));

#[cfg(test)]
mod tests {
    use crate::detectors::json_lines::NDJSON;
    use pretty_assertions::assert_eq;

    #[test]
    fn json_lines_is_named_by_the_media_type_its_tooling_registers() {
        assert_eq!(NDJSON.to_string(), "application/x-ndjson");
    }
}
