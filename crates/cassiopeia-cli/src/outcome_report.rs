use crate::feedback::PriorState;
use cassiopeia_terminal_style::{
    byte_size::human_size,
    paint::{join, paint},
    palette::{ACCENT, HIGHLIGHT, MUTED, PRIMARY},
    rendering::Rendering,
};
use std::path::{Path, PathBuf};

/// The line under a feedback outcome whose command replaced a damaged state file.
const DAMAGED_STATE_REPLACED: &str = "replaced a damaged state file, so runs are counted from zero again";

/// A terminal-final outcome of a one-shot CLI command: an artefact was written or produced and the
/// command is done. One cohesive concept (command completion), so every variant renders through the
/// same compact, `--version`-style two-line report, with a third line only for a note the command
/// has to add.
#[derive(Debug, Clone)]
pub enum Outcome {
    /// A default configuration file was written.
    ConfigurationWritten { path: PathBuf, size: u64 },
    /// A pipeline manifest file was written.
    ManifestWritten { path: PathBuf, size: u64 },
    /// The command-line reference Markdown was written.
    CommandReferenceWritten { path: PathBuf, size: u64 },
    /// The diagnostic codes reference Markdown was written.
    DiagnosticCodesReferenceWritten { path: PathBuf, size: u64 },
    /// A JSON5 mapping was converted to plain JSON.
    MappingConverted { path: PathBuf, size: u64 },
    /// A JSON5 mapping was formatted in place.
    MappingFormatted { path: PathBuf },
    /// A JSON Schema was dereferenced; its expanded payload has already gone to stdout.
    SchemaDereferenced { schema: PathBuf },
    /// The position or positions of a cursor, of any kind of input, were reset in its store.
    CursorReset { store: PathBuf },
    /// First mappings of NGSI-v2 entity types were written, beside the list that routes to them.
    MappingsScaffolded { list: PathBuf },
    /// Feedback notices were turned on in their state file, which held `prior` before.
    FeedbackNoticesTurnedOn { state: PathBuf, prior: PriorState },
    /// Feedback notices were turned off in their state file, which held `prior` before.
    FeedbackNoticesTurnedOff { state: PathBuf, prior: PriorState },
}

impl Outcome {
    /// The pieces the two-line report is built from: the path whose file name anchors the identity
    /// line, the written size when one is meaningful, and the verb and subject of the detail line.
    fn describe(&self) -> (&Path, Option<u64>, &'static str, &'static str) {
        match self {
            Outcome::ConfigurationWritten { path, size } => (path, Some(*size), "written", "default configuration"),
            Outcome::ManifestWritten { path, size } => (path, Some(*size), "written", "pipeline manifest"),
            Outcome::CommandReferenceWritten { path, size } => (path, Some(*size), "written", "command reference"),
            Outcome::DiagnosticCodesReferenceWritten { path, size } => (path, Some(*size), "written", "diagnostic codes reference"),
            Outcome::MappingConverted { path, size } => (path, Some(*size), "converted", "JSON mapping"),
            Outcome::MappingFormatted { path } => (path, None, "formatted", "JSON5 mapping"),
            Outcome::SchemaDereferenced { schema } => (schema, None, "dereferenced", "JSON Schema"),
            Outcome::CursorReset { store } => (store, None, "reset", "cursor store"),
            Outcome::MappingsScaffolded { list } => (list, None, "scaffolded", "NGSI-v2 mappings"),
            Outcome::FeedbackNoticesTurnedOn { state, .. } => (state, None, "turned on", "feedback notices"),
            Outcome::FeedbackNoticesTurnedOff { state, .. } => (state, None, "turned off", "feedback notices"),
        }
    }

    /// What the command has to add under the report, if anything.
    const fn note(&self) -> Option<&'static str> {
        match self {
            Outcome::FeedbackNoticesTurnedOn {
                prior: PriorState::Damaged, ..
            }
            | Outcome::FeedbackNoticesTurnedOff {
                prior: PriorState::Damaged, ..
            } => Some(DAMAGED_STATE_REPLACED),
            Outcome::FeedbackNoticesTurnedOn {
                prior: PriorState::Readable, ..
            }
            | Outcome::FeedbackNoticesTurnedOff {
                prior: PriorState::Readable, ..
            }
            | Outcome::ConfigurationWritten { .. }
            | Outcome::ManifestWritten { .. }
            | Outcome::CommandReferenceWritten { .. }
            | Outcome::DiagnosticCodesReferenceWritten { .. }
            | Outcome::MappingConverted { .. }
            | Outcome::MappingFormatted { .. }
            | Outcome::SchemaDereferenced { .. }
            | Outcome::CursorReset { .. }
            | Outcome::MappingsScaffolded { .. } => None,
        }
    }
}

/// Renders a one-shot command outcome as a compact report matching `--version` and `profile`: an
/// identity line (file name, and size when known) over a detail line (the action and its subject),
/// with no leading status symbol, and a muted note line under them when the outcome has one.
///
/// Parameterised over [`Rendering`] so both the coloured and plain forms are testable without a
/// terminal.
#[must_use]
pub fn render_outcome(outcome: &Outcome, rendering: Rendering) -> String {
    let (path, size, action, subject) = outcome.describe();

    let mut identity = vec![paint(PRIMARY, &file_name(path), rendering)];
    if let Some(size) = size {
        identity.push(paint(MUTED, &human_size(size), rendering));
    }

    let detail = join(&[paint(ACCENT, action, rendering), paint(HIGHLIGHT, subject, rendering)], rendering);
    let report = format!("{}\n{}", join(&identity, rendering), detail);
    match outcome.note() {
        Some(note) => format!("{report}\n{}", paint(MUTED, note, rendering)),
        None => report,
    }
}

/// The file name of a path as a display string, falling back to the whole path when it has none.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use crate::{
        feedback::PriorState,
        outcome_report::{Outcome, render_outcome},
    };
    use cassiopeia_terminal_style::rendering::Rendering;
    use pretty_assertions::assert_eq;
    use std::path::PathBuf;

    const ESCAPE: char = '\u{1b}';

    #[test]
    fn a_written_configuration_renders_identity_over_detail() {
        let outcome = Outcome::ConfigurationWritten {
            path: PathBuf::from("config.toml"),
            size: 1229,
        };

        assert_eq!(
            render_outcome(&outcome, Rendering::Plain),
            "config.toml \u{b7} 1.2 KiB\nwritten \u{b7} default configuration"
        );
    }

    #[test]
    fn scaffolded_mappings_are_named_by_their_list() {
        let outcome = Outcome::MappingsScaffolded {
            list: PathBuf::from("out/mappings.json5"),
        };

        assert_eq!(render_outcome(&outcome, Rendering::Plain), "mappings.json5\nscaffolded \u{b7} NGSI-v2 mappings");
    }

    #[test]
    fn turning_feedback_notices_off_names_their_state_file() {
        let outcome = Outcome::FeedbackNoticesTurnedOff {
            state: PathBuf::from("state/feedback-notices.json"),
            prior: PriorState::Readable,
        };

        assert_eq!(
            render_outcome(&outcome, Rendering::Plain),
            "feedback-notices.json\nturned off \u{b7} feedback notices"
        );
    }

    #[test]
    fn turning_feedback_notices_on_names_their_state_file() {
        let outcome = Outcome::FeedbackNoticesTurnedOn {
            state: PathBuf::from("state/feedback-notices.json"),
            prior: PriorState::Readable,
        };

        assert_eq!(
            render_outcome(&outcome, Rendering::Plain),
            "feedback-notices.json\nturned on \u{b7} feedback notices"
        );
    }

    #[test]
    fn turning_feedback_notices_off_over_a_damaged_state_file_says_it_was_replaced() {
        let outcome = Outcome::FeedbackNoticesTurnedOff {
            state: PathBuf::from("state/feedback-notices.json"),
            prior: PriorState::Damaged,
        };

        assert_eq!(
            render_outcome(&outcome, Rendering::Plain),
            "feedback-notices.json\nturned off \u{b7} feedback notices\nreplaced a damaged state file, so runs are counted from zero again"
        );
    }

    #[test]
    fn turning_feedback_notices_on_over_a_damaged_state_file_says_it_was_replaced() {
        let outcome = Outcome::FeedbackNoticesTurnedOn {
            state: PathBuf::from("state/feedback-notices.json"),
            prior: PriorState::Damaged,
        };

        assert_eq!(
            render_outcome(&outcome, Rendering::Plain),
            "feedback-notices.json\nturned on \u{b7} feedback notices\nreplaced a damaged state file, so runs are counted from zero again"
        );
    }

    #[test]
    fn a_written_manifest_names_the_pipeline_manifest() {
        let outcome = Outcome::ManifestWritten {
            path: PathBuf::from("out/manifest.toml"),
            size: 2048,
        };

        assert_eq!(
            render_outcome(&outcome, Rendering::Plain),
            "manifest.toml \u{b7} 2.0 KiB\nwritten \u{b7} pipeline manifest"
        );
    }

    #[test]
    fn written_markdown_names_the_command_reference() {
        let outcome = Outcome::CommandReferenceWritten {
            path: PathBuf::from("cli.md"),
            size: 512,
        };

        assert_eq!(
            render_outcome(&outcome, Rendering::Plain),
            "cli.md \u{b7} 512 B\nwritten \u{b7} command reference"
        );
    }

    #[test]
    fn written_markdown_names_the_diagnostic_codes_reference() {
        let outcome = Outcome::DiagnosticCodesReferenceWritten {
            path: PathBuf::from("diagnostic-codes.md"),
            size: 2048,
        };

        assert_eq!(
            render_outcome(&outcome, Rendering::Plain),
            "diagnostic-codes.md \u{b7} 2.0 KiB\nwritten \u{b7} diagnostic codes reference"
        );
    }

    #[test]
    fn a_converted_mapping_names_the_json_mapping() {
        let outcome = Outcome::MappingConverted {
            path: PathBuf::from("mapping.json"),
            size: 4096,
        };

        assert_eq!(
            render_outcome(&outcome, Rendering::Plain),
            "mapping.json \u{b7} 4.0 KiB\nconverted \u{b7} JSON mapping"
        );
    }

    #[test]
    fn a_formatted_mapping_omits_the_size() {
        let outcome = Outcome::MappingFormatted {
            path: PathBuf::from("mapping.json5"),
        };

        assert_eq!(render_outcome(&outcome, Rendering::Plain), "mapping.json5\nformatted \u{b7} JSON5 mapping");
    }

    #[test]
    fn a_dereferenced_schema_omits_the_size() {
        let outcome = Outcome::SchemaDereferenced {
            schema: PathBuf::from("schemas/Building.json"),
        };

        assert_eq!(render_outcome(&outcome, Rendering::Plain), "Building.json\ndereferenced \u{b7} JSON Schema");
    }

    #[test]
    fn a_reset_cursor_names_its_store() {
        let outcome = Outcome::CursorReset {
            store: PathBuf::from("cursors/rivm-air.redb"),
        };

        assert_eq!(render_outcome(&outcome, Rendering::Plain), "rivm-air.redb\nreset \u{b7} cursor store");
    }

    #[test]
    fn a_plain_outcome_carries_no_escape_codes() {
        let outcome = Outcome::ConfigurationWritten {
            path: PathBuf::from("config.toml"),
            size: 1229,
        };

        assert!(!render_outcome(&outcome, Rendering::Plain).contains(ESCAPE));
    }

    #[test]
    fn a_coloured_outcome_carries_escape_codes() {
        let outcome = Outcome::ConfigurationWritten {
            path: PathBuf::from("config.toml"),
            size: 1229,
        };

        assert!(render_outcome(&outcome, Rendering::Colored).contains(ESCAPE));
    }
}
