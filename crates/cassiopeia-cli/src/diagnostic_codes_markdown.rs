//! The diagnostic codes reference, `docs/diagnostic-codes.md`, rendered from the documentation of
//! every code.

use cassiopeia_diagnostic::code::diagnostic_code::{DiagnosticCode, Subsystem};
use std::iter::once;
use strum::{EnumMessage, IntoEnumIterator};

/// The opening of the page, ahead of the first subsystem.
const INTRODUCTION: &str = "# Diagnostic codes

Every warning and error Cassiopeia reports carries a code, such as `broker-entity-rejected`: the subsystem that raised it, then the reason within that subsystem. Codes are stable, so they can be searched for in logs and quoted in a question or a bug report. The run summary counts them under `Reasons`, as [Read the run summary](running.md#read-the-run-summary) describes, and the help line under a fatal error links to its code's entry on this page.

Each section below is one subsystem, and each entry one of its codes.";

/// Renders the diagnostic codes reference as Markdown: the introduction, then one section per
/// subsystem, each with an entry for every one of its codes, in the order [`DiagnosticCode::all`]
/// gives.
///
/// A section's and an entry's heading is the token it documents, set as code. Heading anchors drop
/// the backticks, so a code's entry is anchored by the code itself, on GitHub and on the
/// documentation site alike.
#[must_use]
pub fn diagnostic_codes_markdown() -> String {
    let blocks: Vec<String> = once(INTRODUCTION.to_owned()).chain(Subsystem::iter().map(subsystem_section)).collect();
    format!("{}\n", blocks.join("\n\n"))
}

/// One subsystem's section: its heading, what the subsystem does, and an entry per code.
fn subsystem_section(subsystem: Subsystem) -> String {
    let codes = DiagnosticCode::all().filter(|code| Subsystem::from(code) == subsystem).map(code_entry);
    let blocks: Vec<String> = once(format!("## `{subsystem}`"))
        .chain(subsystem.get_documentation().map(paragraphs))
        .chain(codes)
        .collect();
    blocks.join("\n\n")
}

/// One code's entry: its heading and what it means.
fn code_entry(code: DiagnosticCode) -> String {
    let blocks: Vec<String> = once(format!("### `{code}`")).chain(code.documentation().map(paragraphs)).collect();
    blocks.join("\n\n")
}

/// Rejoins each paragraph of a doc comment onto one line, since a doc comment wraps its paragraphs
/// across source lines and a Markdown paragraph is kept on one, and separates paragraphs with a blank
/// line, as an empty doc comment line does.
fn paragraphs(documentation: &str) -> String {
    let joined: Vec<String> = documentation
        .split("\n\n")
        .map(|paragraph| paragraph.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|paragraph| !paragraph.is_empty())
        .collect();
    joined.join("\n\n")
}

#[cfg(test)]
mod tests {
    use crate::diagnostic_codes_markdown::{diagnostic_codes_markdown, paragraphs};
    use cassiopeia_diagnostic::code::diagnostic_code::{DiagnosticCode, Subsystem};
    use pretty_assertions::assert_eq;
    use strum::IntoEnumIterator;

    /// The page as published in the documentation.
    const PUBLISHED: &str = include_str!("../../../docs/diagnostic-codes.md");

    #[test]
    fn the_published_page_matches_the_documentation_of_every_code() {
        assert_eq!(
            diagnostic_codes_markdown(),
            PUBLISHED,
            "docs/diagnostic-codes.md is out of date: run `cassiopeia markdown` in docs/ to render it again"
        );
    }

    #[test]
    fn every_code_has_exactly_one_entry_headed_by_its_token() {
        let page = diagnostic_codes_markdown();
        for code in DiagnosticCode::all() {
            let heading = format!("\n### `{code}`\n");
            assert_eq!(page.matches(heading.as_str()).count(), 1, "{code}");
        }
    }

    #[test]
    fn the_subsystems_appear_in_order_each_headed_by_its_token() {
        let page = diagnostic_codes_markdown();
        let positions: Vec<usize> = Subsystem::iter().filter_map(|subsystem| page.find(&format!("\n## `{subsystem}`\n"))).collect();

        assert_eq!(positions.len(), Subsystem::iter().count());
        assert!(positions.is_sorted());
    }

    #[test]
    fn every_entry_follows_its_own_subsystem_heading() {
        let page = diagnostic_codes_markdown();
        for code in DiagnosticCode::all() {
            let section = page.find(&format!("\n## `{}`\n", Subsystem::from(code)));
            let entry = page.find(&format!("\n### `{code}`\n"));
            assert!(matches!((section, entry), (Some(section), Some(entry)) if section < entry), "{code}");
        }
    }

    #[test]
    fn a_paragraph_wrapped_across_source_lines_is_rejoined_onto_one_line() {
        assert_eq!(
            paragraphs("The broker named one entity of a batch as rejected in a 207 Multi-Status body (ETSI GS CIM\n009 v1.9.1 clause 5.2.17).\n"),
            "The broker named one entity of a batch as rejected in a 207 Multi-Status body (ETSI GS CIM 009 v1.9.1 clause 5.2.17)."
        );
    }

    #[test]
    fn paragraphs_split_by_an_empty_doc_line_stay_apart() {
        assert_eq!(
            paragraphs("A key has no effect.\n\nExists for mapping format v4 only, and is removed\nwith it.\n"),
            "A key has no effect.\n\nExists for mapping format v4 only, and is removed with it."
        );
    }

    #[test]
    fn the_page_ends_with_one_newline() {
        let page = diagnostic_codes_markdown();

        assert!(page.ends_with('\n'));
        assert!(!page.ends_with("\n\n"));
    }
}
