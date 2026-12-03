use crate::stages::entity_template_field::entity_template_field;
use cassiopeia_batch_sink::{counted_example::CountedExample, recurring::Recurring};
use cassiopeia_diagnostic::{
    code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode},
    context_field::ContextField,
    diagnostic::Diagnostic,
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};
use cassiopeia_ir::sited::Sited;
use cassiopeia_ngsi_ld::entity::attribute_path::AttributePath;

/// The diagnostic naming one attribute whose instances, given by the items of its declaration's
/// `each`, were dropped because their `datasetId` holds a comma, which the `datasetId` query parameter
/// of the NGSI-LD API separates URIs with (ETSI GS CIM 009 v1.9.1 clauses 6.4.3.2, 6.5.3.1 and
/// 6.18.3.2).
///
/// One diagnostic per attribute or sub-attribute, named by its path, however many items dropped an
/// instance, with the first `datasetId` it met on the headline.
pub(crate) fn comma_dataset_id_diagnostic(attribute: Sited<AttributePath>, record: &CountedExample) -> Diagnostic {
    let headline = format!(
        "Attribute `{attribute}` dropped the instance an item gave with the `datasetId` `{}`, whose comma no `datasetId` query can select",
        record.example
    );

    DiagnosticBuilder::new(Severity::Warning, DiagnosticCode::Extractor(ExtractorCode::DatasetIdHasComma), headline)
        .with_optional_context(entity_template_field(&attribute))
        .with_context(ContextField::Attribute(attribute.into_declaration()))
        .with_occurrences(record.occurrences())
        .build()
}

#[cfg(test)]
mod tests {
    use crate::{
        stages::{batch_sink_report::report_sink, comma_dataset_id_report::comma_dataset_id_diagnostic},
        test_reporter::RecordingReporter,
    };
    use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode};
    use cassiopeia_extractor::comma_dataset_ids::CommaDatasetIds;
    use cassiopeia_ir::sited::Sited;
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
    use pretty_assertions::assert_eq;

    #[test]
    fn each_attribute_is_one_diagnostic_naming_the_first_dataset_id_and_counting_every_drop() {
        let sink = CommaDatasetIds::new();
        let count = || Sited::new(None, AttributePath::top_level(NameBuf::new("count").unwrap()));
        sink.record(count(), "urn:ngsi-ld:Dataset:a,b");
        sink.record(count(), "urn:ngsi-ld:Dataset:c,d");
        let reporter = RecordingReporter::new();

        assert_eq!(report_sink(&reporter, sink, comma_dataset_id_diagnostic), 2);
        let diagnostics = reporter.diagnostics();
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, DiagnosticCode::Extractor(ExtractorCode::DatasetIdHasComma));
        assert_eq!(
            diagnostics[0].headline,
            "Attribute `count` dropped the instance an item gave with the `datasetId` `urn:ngsi-ld:Dataset:a,b`, whose comma no `datasetId` query can select"
        );
    }
}
