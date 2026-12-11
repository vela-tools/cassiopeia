//! Rendering one [`Diagnostic`] as terminal lines.
//!
//! The function is pure: a diagnostic, a verbosity, and a rendering in, ready-to-print lines out.
//! Both forms can be asserted exactly without a terminal, and the policy for what shows at
//! which level lives in one readable place rather than spread through the backend.
//!
//! Every piece of text a diagnostic carries is printed with its control characters escaped. Most of
//! it can come from outside: a broker's `detail`, the column names in a CSV header, a source's error
//! message in the cause chain. A detail that spans lines keeps them, each hung under the text it
//! belongs to, while the headline, a one-line summary, keeps to its line.

use anstyle::Style;
use cassiopeia_common::captured_body::{BodyCapture, CapturedBody};
use cassiopeia_diagnostic::{cause::Cause, context_field::ContextField, diagnostic::Diagnostic, severity::Severity, verbosity::Verbosity};
use cassiopeia_terminal_style::{
    byte_size::human_size,
    connector::{DETAIL_INDENT, connector, continuation},
    control_character::escape_control_characters,
    paint::{join, paint},
    palette::{CAUTION, ERROR, FRAME},
    rendering::Rendering,
    symbol::{ERROR_SYMBOL, WARN_SYMBOL},
};

/// The widest label the detail rows align to, chosen so the longest label still leaves a gap.
const LABEL_WIDTH: usize = 12;

/// How many detail lines the concise form allows under a headline.
const CONCISE_DETAIL_LINES: usize = 2;

/// Renders a diagnostic as the lines to print, headline first.
///
/// The concise form is a headline plus at most two unlabelled detail lines: what a reader needs to
/// know without being told everything. The verbose form drops the headline's qualifier (it becomes
/// a row of its own) and lists the cause chain ahead of every context field.
#[must_use]
pub fn diagnostic_lines(diagnostic: &Diagnostic, verbosity: Verbosity, rendering: Rendering) -> Vec<String> {
    let (headline, details, label_width) = match verbosity {
        Verbosity::Concise => (concise_headline(diagnostic, rendering), concise_details(diagnostic), 0),
        Verbosity::Full => (plain_headline(diagnostic, rendering), full_details(diagnostic), LABEL_WIDTH),
    };

    let total = details.len();
    let mut lines = Vec::with_capacity(total + 1);
    lines.push(headline);
    for (index, detail) in details.iter().enumerate() {
        // The further lines of a detail start under its text: past the connector and, in the verbose
        // form, past the label.
        let hang = format!(
            "{DETAIL_INDENT}{} {}",
            paint(FRAME, continuation(index, total), rendering),
            " ".repeat(label_width)
        );
        lines.push(format!(
            "{DETAIL_INDENT}{} {}",
            paint(FRAME, connector(index, total), rendering),
            hung(detail, &hang)
        ));
    }
    lines
}

/// `text` with every line after its first started after `indent`, and every control character but
/// the line breaks escaped.
///
/// A cause can span lines of its own, such as a parser's excerpt of a document, and reads best laid
/// out as it was written. Starting each further line after `indent` keeps it under the text it
/// belongs to, so a line break in text from outside cannot print a line that passes for a headline
/// or a row of Cassiopeia's own. A carriage return before a line feed is part of the line break; any
/// other is escaped, so it cannot return to the start of a line and print over it.
fn hung(text: &str, indent: &str) -> String {
    text.lines().map(escape_control_characters).collect::<Vec<_>>().join(&format!("\n{indent}"))
}

/// The glyph a severity is prefixed with.
const fn symbol_for(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => ERROR_SYMBOL,
        Severity::Warning => WARN_SYMBOL,
    }
}

/// The colour a severity's glyph carries.
const fn style_for(severity: Severity) -> Style {
    match severity {
        Severity::Error => ERROR,
        Severity::Warning => CAUTION,
    }
}

/// The headline with only its glyph coloured, so the message itself stays readable on any terminal.
fn plain_headline(diagnostic: &Diagnostic, rendering: Rendering) -> String {
    let severity = diagnostic.severity();
    format!(
        "{} {}",
        paint(style_for(severity), symbol_for(severity), rendering),
        escape_control_characters(diagnostic.headline())
    )
}

/// The concise headline, with the qualifier the verbose form would list as a row appended after the
/// shared middot separator.
fn concise_headline(diagnostic: &Diagnostic, rendering: Rendering) -> String {
    let severity = diagnostic.severity();
    let mut segments = vec![escape_control_characters(diagnostic.headline()).into_owned()];
    segments.extend(diagnostic.defining().iter().filter_map(qualifier));

    format!("{} {}", paint(style_for(severity), symbol_for(severity), rendering), join(&segments, rendering))
}

/// The value a field contributes to the concise headline after the middot, if any.
///
/// Only a status qualifies: it is the one fact short enough to sit on the headline and specific
/// enough to be worth putting there. Matching every variant means adding a field forces this policy
/// to be revisited, which is what keeps presentation out of the diagnostic vocabulary.
fn qualifier(field: &ContextField) -> Option<String> {
    match field {
        ContextField::HttpStatus(status) => Some(status.as_u16().to_string()),
        ContextField::Endpoint(_)
        | ContextField::ProblemType(_)
        | ContextField::EntityType(_)
        | ContextField::EntityTemplate(_)
        | ContextField::Schema(_)
        | ContextField::Attribute(_)
        | ContextField::InstancePath(_)
        | ContextField::SchemaPath(_)
        | ContextField::Keyword(_)
        | ContextField::Detail(_)
        | ContextField::RenamedColumn(_)
        | ContextField::UnitText(_)
        | ContextField::Entities { .. }
        | ContextField::Source(_)
        | ContextField::Collection(_)
        | ContextField::MappingDocument(_)
        | ContextField::Attempt { .. }
        | ContextField::PayloadBytes(_)
        | ContextField::BodyEcho(_)
        | ContextField::RegistrationId(_)
        | ContextField::BatchSize(_) => None,
    }
}

/// The peer's own explanation, if this field is one.
const fn explanation(field: &ContextField) -> Option<&str> {
    match field {
        ContextField::Detail(detail) => Some(detail.as_str()),
        ContextField::HttpStatus(_)
        | ContextField::Endpoint(_)
        | ContextField::ProblemType(_)
        | ContextField::EntityType(_)
        | ContextField::EntityTemplate(_)
        | ContextField::Schema(_)
        | ContextField::Attribute(_)
        | ContextField::InstancePath(_)
        | ContextField::SchemaPath(_)
        | ContextField::Keyword(_)
        | ContextField::RenamedColumn(_)
        | ContextField::UnitText(_)
        | ContextField::Entities { .. }
        | ContextField::Source(_)
        | ContextField::Collection(_)
        | ContextField::MappingDocument(_)
        | ContextField::Attempt { .. }
        | ContextField::PayloadBytes(_)
        | ContextField::BodyEcho(_)
        | ContextField::RegistrationId(_)
        | ContextField::BatchSize(_) => None,
    }
}

/// The concise form's detail lines: the outermost cause, the root cause beneath it, and the peer's
/// explanation, capped so the default view can never grow past a headline plus two lines however much
/// context a diagnostic carries.
///
/// The outermost cause usually names what failed, such as the URL a request went to, and only the
/// root says why, such as a refused connection, so a chain deeper than one shows both ends.
fn concise_details(diagnostic: &Diagnostic) -> Vec<String> {
    let causes = diagnostic.causes();
    let explanation = diagnostic.defining().iter().find_map(explanation);
    let mut details: Vec<String> = Vec::with_capacity(CONCISE_DETAIL_LINES);
    for line in causes.first().into_iter().chain(causes.last()).map(Cause::as_str).chain(explanation) {
        if details.len() < CONCISE_DETAIL_LINES && !details.iter().any(|existing| existing == line) {
            details.push(line.to_owned());
        }
    }
    details
}

/// The verbose form's detail rows: the cause chain first, then every context field, defining before
/// incidental.
fn full_details(diagnostic: &Diagnostic) -> Vec<String> {
    let causes = diagnostic.causes().iter().map(|cause| detail_row("caused by", cause.as_str()));
    let fields = diagnostic.defining().iter().chain(diagnostic.incidental()).map(|field| {
        let (label, value) = field_row(field);
        detail_row(label, &value)
    });
    causes.chain(fields).collect()
}

/// One label-aligned row.
fn detail_row(label: &str, value: &str) -> String {
    format!("{label:<LABEL_WIDTH$}{value}")
}

/// The label and rendered value of one context field.
fn field_row(field: &ContextField) -> (&'static str, String) {
    match field {
        ContextField::HttpStatus(status) => (
            "status",
            match status.canonical_reason() {
                Some(reason) => format!("{} {reason}", status.as_u16()),
                None => status.as_u16().to_string(),
            },
        ),
        ContextField::Endpoint(url) => ("endpoint", url.to_string()),
        ContextField::ProblemType(problem_type) => ("type", problem_type.as_str().to_owned()),
        ContextField::EntityType(entity_type) => ("entity type", entity_type.to_string()),
        ContextField::EntityTemplate(template) => ("template", template.to_string()),
        ContextField::Schema(schema) => ("schema", schema.to_string()),
        ContextField::Attribute(attribute) => ("attribute", attribute.to_string()),
        ContextField::InstancePath(pointer) => ("instance", pointer.as_str().to_owned()),
        ContextField::SchemaPath(pointer) => ("schema", pointer.as_str().to_owned()),
        ContextField::Keyword(keyword) => ("keyword", keyword.to_string()),
        ContextField::Detail(detail) => ("detail", detail.as_str().to_owned()),
        ContextField::RenamedColumn(renamed) => ("renamed", renamed.to_string()),
        ContextField::UnitText(text) => ("unit code", text.as_str().to_owned()),
        ContextField::Entities { first, additional } => (
            "entities",
            if *additional == 0 {
                first.as_str().to_owned()
            } else {
                format!("{} (+{additional})", first.as_str())
            },
        ),
        ContextField::Source(source) => ("source", source.to_string()),
        ContextField::Collection(collection) => ("collection", collection.to_string()),
        ContextField::MappingDocument(document) => ("mapping", document.display().to_string()),
        ContextField::Attempt { attempt, limit } => ("attempt", format!("{attempt}/{limit}")),
        ContextField::PayloadBytes(bytes) => ("payload", human_size(*bytes)),
        ContextField::BodyEcho(body) => ("body", body_value(body)),
        ContextField::RegistrationId(registration) => ("registered", registration.as_str().to_owned()),
        ContextField::BatchSize(size) => ("batch", size.to_string()),
    }
}

/// A captured body squashed onto one line, saying so when it is partial or was never readable.
fn body_value(body: &CapturedBody) -> String {
    let text = body.text();
    let squashed: Vec<&str> = text.split_whitespace().collect();
    let squashed = squashed.join(" ");
    match body.capture() {
        BodyCapture::Complete => squashed,
        BodyCapture::Truncated { total } => format!("{squashed} … of {}", human_size(u64::try_from(*total).unwrap_or(u64::MAX))),
        BodyCapture::Cut => format!("{squashed} …"),
        BodyCapture::Unreadable { reason } => format!("unreadable: {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use crate::backend::terminal::diagnostic_lines::{body_value, diagnostic_lines};
    use cassiopeia_common::{captured_body::CapturedBody, collection::CollectionName, masked_url::MaskedUrl};
    use cassiopeia_csv_column::{column_key::ColumnKey, column_number::ColumnNumber, renamed_column::RenamedColumn};
    use cassiopeia_diagnostic::{
        code::{
            broker_code::BrokerCode,
            diagnostic_code::DiagnosticCode,
            expander_code::ExpanderCode,
            ingest_code::IngestCode,
            mapping_code::MappingCode,
            run_code::RunCode,
            schema_code::SchemaCode,
            transform_code::TransformCode,
        },
        context_field::ContextField,
        detail::Detail,
        diagnostic::Diagnostic,
        diagnostic_builder::DiagnosticBuilder,
        entity_template_name::EntityTemplateName,
        schema_label::SchemaLabel,
        severity::Severity,
        unit_text::UnitText,
        verbosity::Verbosity,
    };
    use cassiopeia_terminal_style::rendering::Rendering;
    use http::StatusCode;
    use iri_rs::IriBuf;
    use pretty_assertions::assert_eq;
    use std::path::PathBuf;
    use url::Url;

    const ESCAPE: char = '\u{1b}';

    /// The broker rejection the approved output is written against.
    fn rejection() -> Diagnostic {
        DiagnosticBuilder::new(
            Severity::Error,
            DiagnosticCode::Broker(BrokerCode::BatchRejected),
            "Broker rejected 100 entities",
        )
        .with_context(ContextField::HttpStatus(StatusCode::UNPROCESSABLE_ENTITY))
        .with_context(ContextField::Endpoint(MaskedUrl::plain(
            Url::parse("https://broker/ngsi-ld/v1/entityOperations/upsert").unwrap(),
        )))
        .with_context(ContextField::ProblemType("https://uri.etsi.org/ngsi-ld/errors/BadRequestData".parse().unwrap()))
        .with_context(ContextField::Entities {
            first: IriBuf::new("urn:ngsi-ld:AirQualityObserved:LJ-001".to_owned()).unwrap(),
            additional: 99,
        })
        .with_context(ContextField::Detail(Detail::new("attribute 'dateObserved' is not a valid DateTime")))
        .build()
    }

    #[test]
    fn the_concise_form_is_a_headline_and_one_explanation() {
        assert_eq!(
            diagnostic_lines(&rejection(), Verbosity::Concise, Rendering::Plain),
            vec![
                "\u{d7} Broker rejected 100 entities \u{b7} 422".to_owned(),
                "  \u{2570}\u{2500} attribute 'dateObserved' is not a valid DateTime".to_owned(),
            ]
        );
    }

    #[test]
    fn the_verbose_form_lists_every_field_and_drops_the_qualifier() {
        assert_eq!(
            diagnostic_lines(&rejection(), Verbosity::Full, Rendering::Plain),
            vec![
                "\u{d7} Broker rejected 100 entities".to_owned(),
                "  \u{251c}\u{2500} status      422 Unprocessable Entity".to_owned(),
                "  \u{251c}\u{2500} endpoint    https://broker/ngsi-ld/v1/entityOperations/upsert".to_owned(),
                "  \u{251c}\u{2500} type        https://uri.etsi.org/ngsi-ld/errors/BadRequestData".to_owned(),
                "  \u{251c}\u{2500} detail      attribute 'dateObserved' is not a valid DateTime".to_owned(),
                "  \u{2570}\u{2500} entities    urn:ngsi-ld:AirQualityObserved:LJ-001 (+99)".to_owned(),
            ]
        );
    }

    #[test]
    fn a_cause_chain_renders_as_labelled_rows_ahead_of_the_context() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Error,
            DiagnosticCode::Broker(BrokerCode::BatchUnreadable),
            "Broker 207 body could not be read",
        )
        .with_cause("expected value at line 1 column 1")
        .with_context(ContextField::HttpStatus(StatusCode::MULTI_STATUS))
        .build();

        let lines = diagnostic_lines(&diagnostic, Verbosity::Full, Rendering::Plain);

        assert_eq!(lines[1], "  \u{251c}\u{2500} caused by   expected value at line 1 column 1");
        assert_eq!(lines[2], "  \u{2570}\u{2500} status      207 Multi-Status");
    }

    #[test]
    fn a_diagnostic_without_a_cause_or_detail_is_a_single_line() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Error,
            DiagnosticCode::Broker(BrokerCode::WorkerPanicked),
            "Broker worker thread panicked",
        )
        .build();

        assert_eq!(
            diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain),
            vec!["\u{d7} Broker worker thread panicked".to_owned()]
        );
    }

    #[test]
    fn renamed_columns_are_listed_only_in_the_verbose_form() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Warning,
            DiagnosticCode::Ingest(IngestCode::ColumnsRenamed),
            "The header of `/data/values.csv` gives more than one column the same record key",
        )
        .with_context(ContextField::RenamedColumn(RenamedColumn {
            wanted: ColumnKey::from("value".to_owned()),
            holder: ColumnNumber::of_index(1),
            column: ColumnNumber::of_index(2),
            key: ColumnKey::from("value@3".to_owned()),
        }))
        .build();

        assert_eq!(
            diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain),
            vec!["! The header of `/data/values.csv` gives more than one column the same record key".to_owned()]
        );
        assert_eq!(
            diagnostic_lines(&diagnostic, Verbosity::Full, Rendering::Plain),
            vec![
                "! The header of `/data/values.csv` gives more than one column the same record key".to_owned(),
                "  \u{2570}\u{2500} renamed     column 3 `value` is read as `value@3`, as column 2 keeps `value`".to_owned(),
            ]
        );
    }

    #[test]
    fn an_unknown_unit_code_is_listed_only_in_the_verbose_form() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Warning,
            DiagnosticCode::Transform(TransformCode::UnitCodeUnknown),
            "Attribute `pm10` is emitted without `unitCode`: `ug/m3` is not a UN/CEFACT Recommendation 20 code",
        )
        .with_context(ContextField::UnitText(UnitText::new("ug/m3")))
        .build();

        assert_eq!(diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain).len(), 1);
        assert_eq!(
            diagnostic_lines(&diagnostic, Verbosity::Full, Rendering::Plain)[1],
            "  \u{2570}\u{2500} unit code   ug/m3"
        );
    }

    #[test]
    fn a_mapping_document_is_listed_only_in_the_verbose_form() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Warning,
            DiagnosticCode::Mapping(MappingCode::V4UnknownKey),
            "Attribute `temperature` in the mapping document at '/maps/sensors.json5' declares a key that has no effect",
        )
        .with_context(ContextField::MappingDocument(PathBuf::from("/maps/sensors.json5")))
        .build();

        assert_eq!(diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain).len(), 1);
        assert_eq!(
            diagnostic_lines(&diagnostic, Verbosity::Full, Rendering::Plain)[1],
            "  \u{2570}\u{2500} mapping     /maps/sensors.json5"
        );
    }

    #[test]
    fn a_collection_is_listed_only_in_the_verbose_form() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Warning,
            DiagnosticCode::Expander(ExpanderCode::CollectionUnmatched),
            "A record of the collection `Citi Bike Stations` is left unmapped",
        )
        .with_context(ContextField::Collection(CollectionName::from("Citi Bike Stations")))
        .build();

        assert_eq!(diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain).len(), 1);
        assert_eq!(
            diagnostic_lines(&diagnostic, Verbosity::Full, Rendering::Plain)[1],
            "  \u{2570}\u{2500} collection  Citi Bike Stations"
        );
    }

    #[test]
    fn an_entity_template_is_listed_only_in_the_verbose_form() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Warning,
            DiagnosticCode::Transform(TransformCode::UnitCodeUnknown),
            "Attribute `code` is emitted without `unitCode`",
        )
        .with_context(ContextField::EntityTemplate(EntityTemplateName::new("models")))
        .build();

        assert_eq!(diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain).len(), 1);
        assert_eq!(
            diagnostic_lines(&diagnostic, Verbosity::Full, Rendering::Plain)[1],
            "  \u{2570}\u{2500} template    models"
        );
    }

    #[test]
    fn a_schema_is_listed_only_in_the_verbose_form() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Warning,
            DiagnosticCode::Schema(SchemaCode::Nonconformant),
            "3 'Building' entities do not conform to the schema of 'dataModel.Building/Building'",
        )
        .with_context(ContextField::Schema(SchemaLabel::new("dataModel.Building/Building")))
        .build();

        assert_eq!(diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain).len(), 1);
        assert_eq!(
            diagnostic_lines(&diagnostic, Verbosity::Full, Rendering::Plain)[1],
            "  \u{2570}\u{2500} schema      dataModel.Building/Building"
        );
    }

    #[test]
    fn a_warning_carries_the_caution_glyph() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Warning,
            DiagnosticCode::Schema(SchemaCode::Nonconformant),
            "1482 'AirQualityObserved' entities do not conform to their schema",
        )
        .build();

        assert!(diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain)[0].starts_with("! "));
    }

    #[test]
    fn plain_output_carries_no_escape_codes() {
        for verbosity in [Verbosity::Concise, Verbosity::Full] {
            for line in diagnostic_lines(&rejection(), verbosity, Rendering::Plain) {
                assert!(!line.contains(ESCAPE));
            }
        }
    }

    #[test]
    fn coloured_output_styles_the_glyph_but_not_the_headline_text() {
        let lines = diagnostic_lines(&rejection(), Verbosity::Full, Rendering::Colored);
        let headline = &lines[0];

        assert!(headline.contains(ESCAPE));
        assert!(headline.ends_with("Broker rejected 100 entities"));
    }

    /// Text that sets the window title and then writes the clipboard, as a broker's `detail` or a CSV
    /// header could carry it.
    const PLANTED: &str = "\u{1b}]0;PWNED-TITLE\u{7}\u{1b}]52;c;UFdORUQ=\u{7}";

    /// How [`PLANTED`] is printed.
    const SHOWN: &str = "\\u{1b}]0;PWNED-TITLE\\u{7}\\u{1b}]52;c;UFdORUQ=\\u{7}";

    /// The opening of an operating system command, which no line of Cassiopeia's own ever holds.
    const OPERATING_SYSTEM_COMMAND: &str = "\u{1b}]";

    #[test]
    fn a_brokers_detail_is_printed_with_its_control_characters_escaped() {
        let diagnostic = DiagnosticBuilder::new(Severity::Error, DiagnosticCode::Broker(BrokerCode::BatchRejected), "Broker rejected 1 entity")
            .with_context(ContextField::HttpStatus(StatusCode::BAD_REQUEST))
            .with_context(ContextField::Detail(Detail::new(PLANTED)))
            .build();

        assert_eq!(
            diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain)[1],
            format!("  \u{2570}\u{2500} {SHOWN}")
        );
        assert_eq!(
            diagnostic_lines(&diagnostic, Verbosity::Full, Rendering::Plain)[2],
            format!("  \u{2570}\u{2500} detail      {SHOWN}")
        );
    }

    #[test]
    fn column_names_from_a_csv_header_are_printed_with_their_control_characters_escaped() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Warning,
            DiagnosticCode::Ingest(IngestCode::ColumnsRenamed),
            format!("The header of `/data/values.csv` gives more than one column the same record key, so 1 column was renamed: column 3 `{PLANTED}` is read as `{PLANTED}@3`, as column 2 keeps `{PLANTED}`"),
        )
        .with_context(ContextField::RenamedColumn(RenamedColumn {
            wanted: ColumnKey::from(PLANTED.to_owned()),
            holder: ColumnNumber::of_index(1),
            column: ColumnNumber::of_index(2),
            key: ColumnKey::from(format!("{PLANTED}@3")),
        }))
        .build();

        let concise = diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Colored);
        let full = diagnostic_lines(&diagnostic, Verbosity::Full, Rendering::Colored);

        assert!(concise[0].ends_with(&format!("column 3 `{SHOWN}` is read as `{SHOWN}@3`, as column 2 keeps `{SHOWN}`")));
        assert!(full[1].ends_with(&format!("renamed     column 3 `{SHOWN}` is read as `{SHOWN}@3`, as column 2 keeps `{SHOWN}`")));
        for line in concise.iter().chain(&full) {
            assert!(!line.contains(OPERATING_SYSTEM_COMMAND), "{line:?}");
        }
    }

    /// A failure whose outermost cause spans lines, the second written to overprint the line above
    /// it, and whose root cause returns to the start of its line.
    fn spanning_causes() -> Diagnostic {
        DiagnosticBuilder::new(Severity::Error, DiagnosticCode::Run(RunCode::Failed), "Run failed")
            .with_cause("the source answered\r\n\u{1b}[1A\u{1b}[2K\u{2713} 100 entities written")
            .with_cause("refused\r\u{2713} written")
            .build()
    }

    #[test]
    fn each_further_line_of_a_cause_hangs_under_its_text_with_its_control_characters_escaped() {
        assert_eq!(
            diagnostic_lines(&spanning_causes(), Verbosity::Concise, Rendering::Plain),
            vec![
                "\u{d7} Run failed".to_owned(),
                "  \u{251c}\u{2500} the source answered\n  \u{2502}  \\u{1b}[1A\\u{1b}[2K\u{2713} 100 entities written".to_owned(),
                "  \u{2570}\u{2500} refused\\r\u{2713} written".to_owned(),
            ]
        );
    }

    #[test]
    fn the_verbose_form_hangs_each_further_line_of_a_cause_under_its_value() {
        assert_eq!(
            diagnostic_lines(&spanning_causes(), Verbosity::Full, Rendering::Plain)[1],
            "  \u{251c}\u{2500} caused by   the source answered\n  \u{2502}              \\u{1b}[1A\\u{1b}[2K\u{2713} 100 entities written"
        );
    }

    #[test]
    fn a_headline_keeps_to_its_line() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Warning,
            DiagnosticCode::Ingest(IngestCode::ColumnsRenamed),
            "column 3 `a\n  \u{2570}\u{2500} b` is read as `a@3`",
        )
        .build();

        assert_eq!(
            diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain),
            vec!["! column 3 `a\\n  \u{2570}\u{2500} b` is read as `a@3`".to_owned()]
        );
    }

    #[test]
    fn the_concise_form_shows_the_outermost_and_the_root_cause_of_a_deeper_chain() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Warning,
            DiagnosticCode::Run(RunCode::CycleRetrying),
            "Attempt 1/3 failed; retrying in 5.0s",
        )
        .with_cause("HTTP request to 'https://example.org/v1.1/Things' failed")
        .with_cause("error sending request")
        .with_cause("connection reset by peer")
        .build();

        assert_eq!(
            diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain),
            vec![
                "! Attempt 1/3 failed; retrying in 5.0s".to_owned(),
                "  \u{251c}\u{2500} HTTP request to 'https://example.org/v1.1/Things' failed".to_owned(),
                "  \u{2570}\u{2500} connection reset by peer".to_owned(),
            ]
        );
    }

    #[test]
    fn the_concise_form_shows_a_single_cause_once_beside_the_explanation() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Error,
            DiagnosticCode::Broker(BrokerCode::BatchRejected),
            "Broker rejected 100 entities",
        )
        .with_cause("the broker refused the batch")
        .with_context(ContextField::Detail(Detail::new("bad date")))
        .build();

        assert_eq!(
            diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain),
            vec![
                "\u{d7} Broker rejected 100 entities".to_owned(),
                "  \u{251c}\u{2500} the broker refused the batch".to_owned(),
                "  \u{2570}\u{2500} bad date".to_owned(),
            ]
        );
    }

    #[test]
    fn the_concise_form_never_grows_past_a_headline_plus_two_lines() {
        let diagnostic = DiagnosticBuilder::new(
            Severity::Error,
            DiagnosticCode::Broker(BrokerCode::BatchRejected),
            "Broker rejected 100 entities",
        )
        .with_cause("outer")
        .with_cause("inner")
        .with_context(ContextField::Detail(Detail::new("bad date")))
        .with_context(ContextField::HttpStatus(StatusCode::BAD_REQUEST))
        .build();

        assert_eq!(diagnostic_lines(&diagnostic, Verbosity::Concise, Rendering::Plain).len(), 3);
    }

    #[test]
    fn a_body_echo_says_how_long_a_cut_body_was_and_only_that_one_whose_length_is_unknown_went_on() {
        assert_eq!(body_value(&CapturedBody::capped(b"no  such\nfeed".to_vec(), 64)), "no such feed");
        assert_eq!(body_value(&CapturedBody::counted(b"busy".to_vec(), 5000, 4)), "busy … of 4.8 KiB");
        assert_eq!(body_value(&CapturedBody::cut(b"busy".to_vec(), 4)), "busy …");
    }
}
