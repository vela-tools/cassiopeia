//! The line under a fatal error that links to its code's entry in the diagnostic codes reference.

use cassiopeia_diagnostic::code::diagnostic_code::DiagnosticCode;
use derive_more::{Constructor, Display};
use iri_rs::{Iri, iri};

/// The diagnostic codes reference on the documentation site, without a version.
///
/// The site serves its newest version only at the unversioned address, so a link naming the
/// running release would break for the newest release itself. Codes are stable, so the newest page
/// explains the codes of every release.
pub const DIAGNOSTIC_CODES_PAGE: Iri<&'static str> = iri!("https://vela-tools.github.io/cassiopeia/docs/reference/diagnostic-codes");

/// The line naming where the code of a fatal error is explained: the code's entry in
/// [`DIAGNOSTIC_CODES_PAGE`], which the code's own token anchors.
///
/// The link ends the line, so terminal link detection and copy-paste never take in a stray full
/// stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Constructor, Display)]
#[display("What {_0} means: {DIAGNOSTIC_CODES_PAGE}#{_0}")]
pub struct CodeReference(DiagnosticCode);

#[cfg(test)]
mod tests {
    use crate::code_reference::{CodeReference, DIAGNOSTIC_CODES_PAGE};
    use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, run_code::RunCode};
    use pretty_assertions::assert_eq;

    #[test]
    fn the_reference_reads_as_written() {
        assert_eq!(
            CodeReference::new(DiagnosticCode::Run(RunCode::MappingUnusable)).to_string(),
            "What run-mapping-unusable means: https://vela-tools.github.io/cassiopeia/docs/reference/diagnostic-codes#run-mapping-unusable"
        );
    }

    #[test]
    fn every_reference_ends_with_the_link_to_its_code() {
        for code in DiagnosticCode::all() {
            let text = CodeReference::new(code).to_string();
            assert!(text.ends_with(&format!("{DIAGNOSTIC_CODES_PAGE}#{code}")), "{text}");
        }
    }

    #[test]
    fn the_page_is_served_over_https_without_a_version() {
        assert_eq!(DIAGNOSTIC_CODES_PAGE.scheme(), "https");
        assert!(DIAGNOSTIC_CODES_PAGE.as_str().ends_with("/docs/reference/diagnostic-codes"));
    }

    #[test]
    fn no_reference_carries_an_exclamation_mark_a_line_break_or_a_non_ascii_character() {
        for code in DiagnosticCode::all() {
            let text = CodeReference::new(code).to_string();
            assert!(!text.contains('!'), "{text}");
            assert!(!text.contains('\n'), "{text}");
            assert!(text.is_ascii(), "{text}");
        }
    }
}
