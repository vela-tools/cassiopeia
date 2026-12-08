//! The reason codes a run summary counts, read from its `Reasons` block.

use derive_more::{AsRef, Display};
use serde::Deserialize;
use std::collections::BTreeSet;
use thiserror::Error;

/// A reason code a run summary names, such as `ingest-source-unavailable`: words of lowercase
/// letters joined by `-`.
#[derive(Debug, Display, AsRef, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
#[as_ref(str)]
pub(crate) struct ReasonCode(String);

impl TryFrom<String> for ReasonCode {
    type Error = ReasonCodeError;

    fn try_from(text: String) -> Result<ReasonCode, ReasonCodeError> {
        let words: Vec<&str> = text.split('-').collect();
        let legal = words.len() >= 2 && words.iter().all(|word| !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_lowercase()));
        if legal { Ok(ReasonCode(text)) } else { Err(ReasonCodeError { text }) }
    }
}

/// A text that is no reason code.
#[derive(Debug, Error)]
#[error("`{text}` is no reason code, which is words of lowercase letters joined by `-`")]
pub(crate) struct ReasonCodeError {
    /// The text read.
    text: String,
}

/// The reason codes the `Reasons` block of a run summary names, none when the summary has no such
/// block.
///
/// The block is a heading `Reasons`, a header row `reason  count  example`, and one row per reason
/// whose first word is the code, up to the first blank line or the end of the text.
pub(crate) fn reason_codes(stderr: &str) -> BTreeSet<ReasonCode> {
    stderr
        .lines()
        .skip_while(|line| line.trim() != "Reasons")
        .skip(2)
        .take_while(|line| !line.trim().is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .filter_map(|code| ReasonCode::try_from(code.to_owned()).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::diagnostics::reason_codes;
    use pretty_assertions::assert_eq;

    #[test]
    fn the_codes_are_read_from_the_rows_of_the_reasons_block() {
        let stderr = "\
Run summary
  errors    1
  warnings  2

Reasons
  reason                             count  example
  ingest-source-unavailable              1  the broker answered 400
  collect-service-paths-unreported       2  2 entities
";

        let codes: Vec<String> = reason_codes(stderr).iter().map(ToString::to_string).collect();

        assert_eq!(codes, ["collect-service-paths-unreported", "ingest-source-unavailable"]);
    }

    #[test]
    fn a_summary_without_a_reasons_block_names_no_code() {
        assert!(reason_codes("Run summary\n  errors  0\n").is_empty());
    }
}
