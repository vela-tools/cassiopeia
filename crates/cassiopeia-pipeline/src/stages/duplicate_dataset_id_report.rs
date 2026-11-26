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

/// The diagnostic naming one attribute whose instances were dropped because an earlier instance
/// resolved to the same `datasetId` in one record, or both to the default instance (ETSI GS CIM 009
/// v1.9.1 clause 4.5.5).
///
/// One diagnostic per attribute or sub-attribute, named by its path, however many records dropped
/// an instance, with the first dataset it met on the headline.
pub(crate) fn duplicate_dataset_id_diagnostic(attribute: Sited<AttributePath>, record: &CountedExample) -> Diagnostic {
    let headline = format!(
        "Attribute `{attribute}` resolved two instances to the `datasetId` `{}`, so every instance after the first was dropped",
        record.example
    );

    DiagnosticBuilder::new(Severity::Warning, DiagnosticCode::Extractor(ExtractorCode::DatasetIdDuplicate), headline)
        .with_optional_context(entity_template_field(&attribute))
        .with_context(ContextField::Attribute(attribute.into_declaration()))
        .with_occurrences(record.occurrences())
        .build()
}

#[cfg(test)]
mod tests {
    use crate::{
        stages::{batch_sink_report::report_sink, duplicate_dataset_id_report::duplicate_dataset_id_diagnostic},
        test_reporter::RecordingReporter,
    };
    use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode};
    use cassiopeia_ir::sited_ref::SitedRef;
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
    use cassiopeia_transformer::duplicate_dataset_ids::DuplicateDatasetIds;
    use pretty_assertions::assert_eq;

    #[test]
    fn each_attribute_is_one_diagnostic_naming_the_first_dataset_and_counting_every_drop() {
        let sink = DuplicateDatasetIds::new();
        let reading = AttributePath::new(NameBuf::new("forecast").unwrap(), vec![NameBuf::new("reading").unwrap()], Vec::new());
        sink.record(SitedRef::new(None, &reading), "@none");
        sink.record(SitedRef::new(None, &reading), "@none");
        let reporter = RecordingReporter::new();

        assert_eq!(report_sink(&reporter, sink, duplicate_dataset_id_diagnostic), 2);
        let diagnostics = reporter.diagnostics();
        assert_eq!(diagnostics[0].code, DiagnosticCode::Extractor(ExtractorCode::DatasetIdDuplicate));
        assert_eq!(
            diagnostics[0].headline,
            "Attribute `forecast.reading` resolved two instances to the `datasetId` `@none`, so every instance after the first was dropped"
        );
    }
}
