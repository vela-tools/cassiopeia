use crate::error::ManifestError;
use cassiopeia_common::{
    input::Input,
    max_body_size::{MaxBodySize, MaxBodySizeError},
};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use std::str::FromStr;

/// Reads a stated `maxBodySize` as the JSON value it is, `null` included.
///
/// A plain `Option` would read `null` as no statement, so a manifest that states `null` would load
/// with the default maximum unannounced; kept as a value, it is refused like any value that is no
/// size. A field the input leaves out stays `None` through the field's default.
///
/// # Errors
///
/// Returns the deserializer's error when the value cannot be read.
pub(super) fn stated<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

/// The maximum an input over `source` states as `maxBodySize`, read from the JSON value the
/// manifest writes, or `None` when it states none.
///
/// The value is read here rather than by serde so a refusal names the input, whatever the value is:
/// a size is text, so a number such as `1024` is refused for its form like a text that is no size.
///
/// # Errors
///
/// Returns [`ManifestError::MaxBodySizeOnLocalSource`] when `source` is a local file, which is read
/// without any request, and [`ManifestError::MaxBodySizeUnreadable`] when the value is no size.
pub(super) fn max_body_size(source: &Input, stated: Option<Value>) -> Result<Option<MaxBodySize>, ManifestError> {
    let Some(stated) = stated else {
        return Ok(None);
    };
    if let Input::Local(path) = source {
        // The error names the path, while the input it came from is dropped.
        return Err(ManifestError::MaxBodySizeOnLocalSource { path: path.clone() });
    }
    let size = match &stated {
        Value::String(text) => MaxBodySize::from_str(text),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => Err(MaxBodySizeError::Form),
    };
    size.map(Some).map_err(|reason| ManifestError::MaxBodySizeUnreadable {
        // The error names the source, while the input it came from is dropped.
        input: Box::new(source.clone()),
        stated: Box::new(stated),
        reason,
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        error::ManifestError,
        input::{ManifestInput, max_body_size::max_body_size},
    };
    use cassiopeia_common::{input::Input, max_body_size::MaxBodySize};
    use pretty_assertions::assert_eq;
    use serde_json::Value;
    use std::{
        path::{Path, PathBuf},
        str::FromStr,
    };

    fn parse(json: &str) -> Result<ManifestInput, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// The input of the remote CSV `https://data.example/feed.csv` that states `max_body_size`, written
    /// as JSON.
    fn remote(max_body_size: &str) -> Result<ManifestInput, serde_json::Error> {
        parse(&format!(
            r#"{{"source": "https://data.example/feed.csv", "mapping": "m.json5", "maxBodySize": {max_body_size}}}"#
        ))
    }

    #[test]
    fn a_size_in_each_unit_loads() {
        for (stated, bytes) in [("512MiB", 512 << 20), ("8GiB", 8 << 30), ("1TiB", 1 << 40), ("1KiB", 1024)] {
            let input = remote(&format!(r#""{stated}""#)).unwrap();

            assert_eq!(input.max_body_size().map(MaxBodySize::bytes), Some(bytes), "{stated}");
        }
    }

    #[test]
    fn an_input_that_states_no_maximum_has_none() {
        let input = parse(r#"{"source": "https://data.example/feed.csv", "mapping": "m.json5"}"#).unwrap();

        assert_eq!(input.max_body_size(), None);
    }

    #[test]
    fn a_value_that_is_no_size_is_refused_naming_the_input_and_the_form_a_size_takes() {
        for stated in [r#""0B""#, "1024", r#""1024""#, r#""1.5GiB""#, r#""10MB""#, "true", r#"["1KiB"]"#, "null"] {
            let error = remote(stated).unwrap_err().to_string();

            assert!(
                error.contains(&format!(
                    "The input 'https://data.example/feed.csv' sets 'maxBodySize' to {stated}, which is no size: a size is a text of a whole number above zero followed by `B`, `KiB`, `MiB`, `GiB` or `TiB`, with no space between them, such as \"512MiB\""
                )),
                "{stated}: {error}"
            );
        }
    }

    #[test]
    fn a_size_of_more_bytes_than_a_count_can_hold_is_refused_naming_the_input() {
        let error = remote(r#""16777216TiB""#).unwrap_err().to_string();

        assert!(
            error.contains("The input 'https://data.example/feed.csv' sets 'maxBodySize' to \"16777216TiB\", which is no size: a size holds at most 18446744073709551615 bytes"),
            "{error}"
        );
    }

    #[test]
    fn a_maximum_on_a_local_source_or_a_file_url_is_refused() {
        for (source, path) in [("data/a.csv", "data/a.csv"), ("file:///tmp/a.csv", "/tmp/a.csv")] {
            let error = parse(&format!(r#"{{"source": "{source}", "mapping": "m.json5", "maxBodySize": "1KiB"}}"#)).unwrap_err();

            assert!(
                error
                    .to_string()
                    .contains(&format!("The input '{path}' is a local file, so it cannot declare 'maxBodySize'")),
                "{source}: {error}"
            );
        }
    }

    #[test]
    fn a_refusal_of_a_local_source_is_typed() {
        let refusal = max_body_size(&Input::Local(PathBuf::from("data/a.csv")), Some(Value::from("1KiB"))).unwrap_err();

        assert!(matches!(refusal, ManifestError::MaxBodySizeOnLocalSource { path } if path.as_path() == Path::new("data/a.csv")));
    }

    #[test]
    fn a_stated_maximum_round_trips_as_it_was_written() {
        let input = remote(r#""1024B""#).unwrap();

        let json = serde_json::to_string(&input).unwrap();

        assert!(json.contains(r#""maxBodySize":"1024B""#), "{json}");
        assert_eq!(parse(&json).unwrap(), input);
        assert_eq!(input.max_body_size(), Some(MaxBodySize::from_str("1024B").unwrap()));
    }

    #[test]
    fn an_input_that_states_no_maximum_writes_none() {
        let json = serde_json::to_string(&parse(r#"{"source": "https://data.example/feed.csv", "mapping": "m.json5"}"#).unwrap()).unwrap();

        assert!(!json.contains("maxBodySize"), "{json}");
    }
}
