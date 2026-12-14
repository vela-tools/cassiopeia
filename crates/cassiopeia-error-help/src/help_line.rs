//! The line under a fatal error that tells a person where to ask for help, chosen by what failed.

use cassiopeia_contact::contact_points::{DISCUSSIONS, mailbox_address};
use cassiopeia_diagnostic::code::{
    broker_code::BrokerCode,
    collect_code::CollectCode,
    diagnostic_code::DiagnosticCode,
    run_code::RunCode,
    schema_code::SchemaCode,
};
use derive_more::Display;

/// The line under a fatal error that tells a person where to ask for help.
///
/// There is one line per kind of failure, and it never rotates: a person who runs the same failing
/// command again reads the same words, so a changed line never suggests a changed error. A link is
/// never followed directly by punctuation, so terminal link detection and copy-paste never take in a
/// stray full stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
pub enum HelpLine {
    /// A failure of what the run was given: a mapping, a schema, a source, a setting.
    #[display("Stuck on {_0}? Ask at {DISCUSSIONS} and paste this error, or write privately to {}", mailbox_address())]
    Input(DiagnosticCode),
    /// A failure at a server the run talks to: a Context Broker, a source's server, the schema
    /// catalog.
    #[display(
        "If {_0} looks like Cassiopeia's fault rather than the server's, tell us at {DISCUSSIONS} which server and version you use, or write privately to {}",
        mailbox_address()
    )]
    Remote(DiagnosticCode),
}

impl HelpLine {
    /// The help line under a fatal error reported under `code`.
    ///
    /// `None` for a panic: the crash report printed at the panic already says where to send it, and
    /// a second pointer under the error would only repeat it.
    #[must_use]
    pub const fn for_code(code: DiagnosticCode) -> Option<HelpLine> {
        match code {
            DiagnosticCode::Broker(broker) => match broker {
                BrokerCode::EntityRejected
                | BrokerCode::BatchRejected
                | BrokerCode::BatchRejectedOpaque
                | BrokerCode::BatchUnreadable
                | BrokerCode::BatchUnaccounted
                | BrokerCode::PayloadTooLarge
                | BrokerCode::RetriesExhausted
                | BrokerCode::TransportFailed
                | BrokerCode::EntityDropped
                | BrokerCode::DeliveryFailed => Some(HelpLine::Remote(code)),
                BrokerCode::SerializationFailed | BrokerCode::WorkerPoolGone | BrokerCode::SpoolFailed | BrokerCode::TenantHeaderInvalid => {
                    Some(HelpLine::Input(code))
                }
                BrokerCode::WorkerPanicked => None,
            },
            DiagnosticCode::Catalog(_) => Some(HelpLine::Remote(code)),
            DiagnosticCode::Collect(collect) => match collect {
                CollectCode::DatastreamsMissing
                | CollectCode::FeaturesOfInterestUnserved
                | CollectCode::EntitiesUndated
                | CollectCode::ServicePathsUnreported => Some(HelpLine::Remote(code)),
                CollectCode::LimitReached
                | CollectCode::RangeEmpty
                | CollectCode::MultiDatastreamsUnread
                | CollectCode::CursorSelectionChanged
                | CollectCode::BodyTooLarge => Some(HelpLine::Input(code)),
            },
            DiagnosticCode::Context(_)
            | DiagnosticCode::Expander(_)
            | DiagnosticCode::Extractor(_)
            | DiagnosticCode::Geometry(_)
            | DiagnosticCode::Ingest(_)
            | DiagnosticCode::Mapping(_)
            | DiagnosticCode::Resolver(_)
            | DiagnosticCode::Transform(_) => Some(HelpLine::Input(code)),
            DiagnosticCode::Run(run) => match run {
                RunCode::Failed
                | RunCode::CycleFailed
                | RunCode::CycleRetrying
                | RunCode::MappingUnusable
                | RunCode::ResolutionFailed
                | RunCode::OutputFailed
                | RunCode::ReportUnwritable
                | RunCode::LogUnwritable
                | RunCode::Misconfigured
                | RunCode::CursorUnusable => Some(HelpLine::Input(code)),
                RunCode::StagePanic => None,
            },
            DiagnosticCode::Schema(schema) => match schema {
                SchemaCode::FetchFailed => Some(HelpLine::Remote(code)),
                SchemaCode::Nonconformant | SchemaCode::Absent | SchemaCode::Unusable => Some(HelpLine::Input(code)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::help_line::HelpLine;
    use cassiopeia_contact::contact_points::{DISCUSSIONS, mailbox_address};
    use cassiopeia_diagnostic::code::{
        broker_code::BrokerCode,
        catalog_code::CatalogCode,
        collect_code::CollectCode,
        diagnostic_code::DiagnosticCode,
        ingest_code::IngestCode,
        run_code::RunCode,
        schema_code::SchemaCode,
    };
    use pretty_assertions::assert_eq;

    const PANICS: [DiagnosticCode; 2] = [DiagnosticCode::Run(RunCode::StagePanic), DiagnosticCode::Broker(BrokerCode::WorkerPanicked)];

    /// Every line some code is helped by, rendered, with the code it names.
    fn rendered() -> impl Iterator<Item = (DiagnosticCode, String)> {
        DiagnosticCode::all().filter_map(|code| HelpLine::for_code(code).map(|line| (code, line.to_string())))
    }

    #[test]
    fn every_code_but_a_panic_has_a_help_line() {
        for code in DiagnosticCode::all().filter(|code| !PANICS.contains(code)) {
            assert!(HelpLine::for_code(code).is_some(), "{code} has no help line");
        }
    }

    #[test]
    fn a_panic_has_no_help_line_because_the_crash_report_already_names_where_to_send_it() {
        for code in PANICS {
            assert_eq!(HelpLine::for_code(code), None, "{code}");
        }
    }

    #[test]
    fn a_failure_of_what_the_run_was_given_points_to_the_input_line() {
        for code in [
            DiagnosticCode::Run(RunCode::MappingUnusable),
            DiagnosticCode::Run(RunCode::Misconfigured),
            DiagnosticCode::Schema(SchemaCode::Nonconformant),
            DiagnosticCode::Ingest(IngestCode::SourceUnavailable),
            DiagnosticCode::Collect(CollectCode::BodyTooLarge),
            DiagnosticCode::Broker(BrokerCode::TenantHeaderInvalid),
        ] {
            assert_eq!(HelpLine::for_code(code), Some(HelpLine::Input(code)), "{code}");
        }
    }

    #[test]
    fn a_failure_at_a_server_points_to_the_remote_line() {
        for code in [
            DiagnosticCode::Broker(BrokerCode::EntityRejected),
            DiagnosticCode::Broker(BrokerCode::TransportFailed),
            DiagnosticCode::Catalog(CatalogCode::SchemaDownloadFailed),
            DiagnosticCode::Collect(CollectCode::DatastreamsMissing),
            DiagnosticCode::Schema(SchemaCode::FetchFailed),
        ] {
            assert_eq!(HelpLine::for_code(code), Some(HelpLine::Remote(code)), "{code}");
        }
    }

    #[test]
    fn the_input_line_reads_as_written() {
        assert_eq!(
            HelpLine::Input(DiagnosticCode::Run(RunCode::MappingUnusable)).to_string(),
            format!(
                "Stuck on run-mapping-unusable? Ask at {DISCUSSIONS} and paste this error, or write privately to {}",
                mailbox_address()
            )
        );
    }

    #[test]
    fn the_remote_line_reads_as_written() {
        assert_eq!(
            HelpLine::Remote(DiagnosticCode::Broker(BrokerCode::EntityRejected)).to_string(),
            format!(
                "If broker-entity-rejected looks like Cassiopeia's fault rather than the server's, tell us at {DISCUSSIONS} which server and version you use, or write privately to {}",
                mailbox_address()
            )
        );
    }

    #[test]
    fn every_line_names_its_code_the_discussions_and_the_mailbox_exactly_once() {
        let discussions = DISCUSSIONS.to_string();
        for (code, text) in rendered() {
            let code = code.to_string();
            for named in [code.as_str(), discussions.as_str(), mailbox_address()] {
                assert_eq!(text.matches(named).count(), 1, "{text} names {named}");
            }
        }
    }

    #[test]
    fn no_link_in_a_line_is_followed_by_punctuation() {
        let discussions = DISCUSSIONS.to_string();
        for (_, text) in rendered() {
            for link in [discussions.as_str(), mailbox_address()] {
                let next = text.split_once(link).and_then(|(_, after)| after.chars().next());
                assert!(matches!(next, None | Some(' ')), "{text} has {next:?} after {link}");
            }
        }
    }

    #[test]
    fn no_line_shows_the_mailto_scheme_an_exclamation_mark_a_line_break_or_a_non_ascii_character() {
        for (_, text) in rendered() {
            assert!(!text.contains("mailto:"), "{text}");
            assert!(!text.contains('!'), "{text}");
            assert!(!text.contains('\n'), "{text}");
            assert!(text.is_ascii(), "{text}");
        }
    }
}
