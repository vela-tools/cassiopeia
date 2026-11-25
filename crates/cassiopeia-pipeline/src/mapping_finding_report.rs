use cassiopeia_diagnostic::{
    code::diagnostic_code::DiagnosticCode,
    context_field::ContextField,
    diagnostic::Diagnostic,
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};
use cassiopeia_mapping::mapping_finding::MappingFinding;
use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
use cassiopeia_reporter::reporter::DiagnosticSink;
use std::path::Path;

/// The one-line summary: the document's top-level attribute the finding is found beneath, and the
/// document, which is all an author needs to find the declaration.
fn headline(document: &Path, attribute: &NameBuf) -> String {
    format!(
        "Attribute `{attribute}` in the mapping document at '{}' declares a key that has no effect",
        document.display()
    )
}

/// The warning naming one finding of reading the mapping document at `document`.
///
/// The document and the top-level attribute are its defining context, and the cause names exactly
/// what was found, so two keys, two attributes declaring the same key, and two documents declaring
/// the same attribute stay distinct findings.
fn finding_diagnostic(document: &Path, finding: &MappingFinding) -> Diagnostic {
    // The diagnostic outlives the finding that names the document and the attribute.
    DiagnosticBuilder::new(
        Severity::Warning,
        DiagnosticCode::Mapping(finding.code()),
        headline(document, finding.attribute()),
    )
    // The diagnostic owns its cause and attribute, since it outlives the finding it reports.
    .with_cause(finding.cause().clone())
    .with_context(ContextField::MappingDocument(document.to_path_buf()))
    .with_context(ContextField::Attribute(AttributePath::top_level(finding.attribute().clone())))
    .build()
}

/// Names every finding of reading the mapping documents `mappings` hold, each document with the path
/// it was loaded from, once each, and returns how many findings that was.
///
/// One warning per finding: each is its own mistake, declared in one place. A run reports these
/// once, before any record is read, so a mapping that several inputs share is named once.
pub(crate) fn report_mapping_findings<'a>(sink: &dyn DiagnosticSink, mappings: impl IntoIterator<Item = (&'a Path, &'a [MappingFinding])>) -> u64 {
    mappings
        .into_iter()
        .flat_map(|(document, findings)| findings.iter().map(move |finding| finding_diagnostic(document, finding)))
        .fold(0, |total: u64, diagnostic| {
            sink.report(&diagnostic);
            total.saturating_add(1)
        })
}

#[cfg(test)]
mod tests {
    use crate::{mapping_finding_report::report_mapping_findings, test_reporter::RecordingReporter};
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, mapping_code::MappingCode},
        context_field::ContextField,
    };
    use cassiopeia_mapping::{mapping_finding::MappingFinding, template::runner::TemplateRunner};
    use cassiopeia_mapping_v4::read::compile;
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
    use pretty_assertions::{assert_eq, assert_ne};
    use std::path::{Path, PathBuf};

    /// The sensors mapping of the issue that brought these warnings: a misspelled transformation, a
    /// target's `sourceField` and `idPattern`, and a synthetic entity on a Property.
    const SENSORS: &str = r#"{
        version: "v4",
        dataModel: "Device",
        identity: { entityName: "{{ sensor }}" },
        attributes: {
            temperature: { source: "{{ t }}", transformaton: "float" },
            refBuilding: {
                type: "Relationship",
                source: "{{ building }}",
                target: { entity: "Building", sourceField: "building_uri", idPattern: "B-\\d+" },
            },
            manufacturer: {
                source: "{{ maker }}",
                syntheticEntity: {
                    dataModel: "Organization",
                    identity: { entityName: "{{ maker }}" },
                    attributes: { name: { source: "{{ maker }}" } },
                },
            },
        },
    }"#;

    fn loaded(document: &str, origin: &str) -> Vec<MappingFinding> {
        compile(document, Path::new(origin), &mut TemplateRunner::new()).expect("the mapping loads").1
    }

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).expect("valid name")
    }

    #[test]
    fn a_mapping_without_ignored_keys_says_nothing_and_counts_nothing() {
        let sink = RecordingReporter::new();
        let mapping = loaded(
            r#"{ version: "v4", dataModel: "Device", identity: { entityName: "{{ id }}" }, attributes: { name: { source: "{{ name }}" } } }"#,
            "device.json5",
        );

        assert_eq!(report_mapping_findings(&sink, [(Path::new("device.json5"), mapping.as_slice())]), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn each_ignored_key_is_one_warning_under_its_code_naming_the_attribute_the_document_and_the_declaration() {
        let sink = RecordingReporter::new();
        let mapping = loaded(SENSORS, "/maps/sensors.json5");

        let total = report_mapping_findings(&sink, [(Path::new("/maps/sensors.json5"), mapping.as_slice())]);

        let reported = sink.diagnostics();
        assert_eq!(total, 4);
        assert_eq!(
            reported
                .iter()
                .map(|diagnostic| (diagnostic.code, diagnostic.headline.as_str()))
                .collect::<Vec<_>>(),
            [
                (
                    DiagnosticCode::Mapping(MappingCode::V4UnknownKey),
                    "Attribute `temperature` in the mapping document at '/maps/sensors.json5' declares a key that has no effect"
                ),
                (
                    DiagnosticCode::Mapping(MappingCode::V4KeyWithoutEffect),
                    "Attribute `refBuilding` in the mapping document at '/maps/sensors.json5' declares a key that has no effect"
                ),
                (
                    DiagnosticCode::Mapping(MappingCode::V4KeyWithoutEffect),
                    "Attribute `refBuilding` in the mapping document at '/maps/sensors.json5' declares a key that has no effect"
                ),
                (
                    DiagnosticCode::Mapping(MappingCode::V4KeyWithoutEffect),
                    "Attribute `manufacturer` in the mapping document at '/maps/sensors.json5' declares a key that has no effect"
                ),
            ]
        );
        assert_eq!(
            reported.iter().map(|diagnostic| diagnostic.causes.clone()).collect::<Vec<_>>(),
            [
                vec!["`temperature` declares `transformaton`, which it does not read: correct the key or remove it".to_owned()],
                vec![
                    "The target of `refBuilding` declares `sourceField`, which nothing reads, since a relationship's object is the entity its `source` names: remove the key".to_owned()
                ],
                vec![
                    "The target of `refBuilding` declares `idPattern`, which nothing reads, since a relationship's object is the entity its `source` names: remove the key".to_owned()
                ],
                vec![
                    "`manufacturer` declares a `syntheticEntity`, which is written only from a top-level Relationship or ListRelationship of the mapping, so no entity is written for it: declare it there or remove it".to_owned()
                ],
            ]
        );
        assert!(reported.iter().all(|diagnostic| diagnostic.occurrences == 1));
        assert_eq!(
            reported[0].defining,
            [
                ContextField::Attribute(AttributePath::top_level(name("temperature"))),
                ContextField::MappingDocument(PathBuf::from("/maps/sensors.json5")),
            ]
        );
    }

    #[test]
    fn a_key_inside_a_synthetic_entity_is_reported_under_the_attribute_declaring_the_synthetic_entity() {
        let sink = RecordingReporter::new();
        let mapping = loaded(
            r#"{
                version: "v4",
                dataModel: "Station",
                identity: { entityName: "{{ station }}" },
                attributes: {
                    owner: {
                        type: "Relationship",
                        syntheticEntity: {
                            dataModel: "Organization",
                            identity: { entityName: "{{ owner_id }}" },
                            attributes: { name: { source: "{{ owner_name }}", trasformation: "string" } },
                        },
                    },
                },
            }"#,
            "stations.json5",
        );

        report_mapping_findings(&sink, [(Path::new("stations.json5"), mapping.as_slice())]);

        let reported = sink.diagnostics();
        assert_eq!(
            reported[0].headline,
            "Attribute `owner` in the mapping document at 'stations.json5' declares a key that has no effect"
        );
        assert_eq!(
            reported[0].causes,
            ["`name` in the syntheticEntity of `owner` declares `trasformation`, which it does not read: correct the key or remove it"]
        );
        assert_eq!(reported[0].defining[0], ContextField::Attribute(AttributePath::top_level(name("owner"))));
    }

    #[test]
    fn two_documents_declaring_the_same_key_are_two_findings() {
        let sink = RecordingReporter::new();
        let document = r#"{ version: "v4", dataModel: "Device", identity: { entityName: "{{ id }}" }, attributes: { name: { source: "{{ name }}", sorce: "{{ id }}" } } }"#;
        let (first, second) = (loaded(document, "a.json5"), loaded(document, "b.json5"));

        let total = report_mapping_findings(&sink, [(Path::new("a.json5"), first.as_slice()), (Path::new("b.json5"), second.as_slice())]);

        let reported = sink.diagnostics();
        assert_eq!(total, 2);
        assert_eq!(reported.len(), 2);
        assert_ne!(reported[0].defining, reported[1].defining);
    }
}
