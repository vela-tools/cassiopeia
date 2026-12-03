use crate::stages::{entity_template_field::entity_template_field, refusal_code::reading_code};
use cassiopeia_diagnostic::{
    cause::causes_of,
    code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode},
    context_field::{ContextField, entity_iri},
    diagnostic::Diagnostic,
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};
use cassiopeia_ir::{
    instance_name::{InstanceName, InstancePart},
    sited::Sited,
};
use cassiopeia_ngsi_ld::entity::attribute_path::AttributePath;
use cassiopeia_unresolved_templates::{unresolved_declaration::UnresolvedDeclaration, unresolved_template::UnresolvedTemplate};

/// The one-line summary: which template failed and where it is declared, an entity it failed for,
/// the attribute, or the instance an item of its `each` gave, that was dropped, and that the entity
/// was kept.
///
/// The headline carries the entity because the concise form shows nothing else: the entities travel
/// as a context field, which is only rendered under `-v`, and a reader who cannot see which record
/// failed has nothing to go and inspect. The dropped attribute is named separately because a failing
/// nested property costs the whole attribute it is declared under.
fn headline(dropped: &Sited<InstanceName>, record: &UnresolvedTemplate) -> String {
    let lost = match dropped.declaration().part() {
        InstancePart::Whole => format!("attribute `{dropped}` was dropped"),
        InstancePart::Item(_) => format!("the instance `{dropped}` was dropped"),
        InstancePart::EachItems => format!("the instances its `each` gives were left out of attribute `{dropped}`"),
    };
    format!("{} for `{}`, so {lost}; the entity itself was kept", record.error, record.entity)
}

/// The diagnostic naming one attribute a template failure dropped.
///
/// One diagnostic per attribute and way its template failed, however many entities lost it: the
/// attribute and the code are the failure, the first entity rides on the headline and as an
/// incidental context field, and the first failure's cause chain names the template as written
/// with what to change, then what Tera objected to. The code is the reader's when a reading filter
/// refused the value (see [`reading_code`]).
pub(crate) fn unresolved_template_diagnostic(
    UnresolvedDeclaration { declaration: attribute, .. }: UnresolvedDeclaration<Sited<InstanceName>>,
    record: &UnresolvedTemplate,
) -> Diagnostic {
    let entities = entity_iri(&record.entity).map(|first| ContextField::Entities {
        first,
        additional: record.occurrences.get() - 1,
    });

    DiagnosticBuilder::new(
        Severity::Warning,
        reading_code(&record.error).unwrap_or(DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable)),
        headline(&attribute, record),
    )
    .with_causes(causes_of(&record.error))
    .with_optional_context(entity_template_field(&attribute))
    .with_context(ContextField::Attribute(AttributePath::top_level(attribute.into_declaration().into_attribute())))
    .with_optional_context(entities)
    .with_occurrences(record.occurrences)
    .build()
}

#[cfg(test)]
mod tests {
    use crate::{
        stages::{batch_sink_report::report_sink, unresolved_template_report::unresolved_template_diagnostic},
        test_reporter::RecordingReporter,
    };
    use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode};
    use cassiopeia_ir::{instance_name::InstanceName, sited::Sited};
    use cassiopeia_mapping::{
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::{
            TemplateSource,
            error::{ResolutionFailure, TemplateError},
            item_position::ItemPosition,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use cassiopeia_unresolved_templates::unresolved_templates::UnresolvedTemplates;
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).expect("valid name")
    }

    fn urn(value: &str) -> NgsiLdUri {
        value.parse().unwrap()
    }

    fn failure() -> TemplateError {
        TemplateError {
            location: TemplateLocation::new(
                Arc::from(Path::new("sensor.json5")),
                TemplateSite::Attribute(AttributePath::top_level(NameBuf::new("codes").unwrap())),
            ),
            failure: Box::new(ResolutionFailure::Decode {
                template: TemplateSource::new("{{ codes | split(pat=' ') }}"),
                source: serde_json::from_str::<serde_json::Value>("[").unwrap_err(),
            }),
        }
    }

    #[test]
    fn one_attribute_is_named_once_with_its_first_entity_however_many_lost_it() {
        let sink = RecordingReporter::new();
        let unresolved = UnresolvedTemplates::new();
        unresolved.record(
            &Sited::new(None, InstanceName::whole(name("dafifCode"))),
            &urn("urn:ngsi-ld:Country:Bonaire"),
            failure(),
        );
        unresolved.record(
            &Sited::new(None, InstanceName::whole(name("dafifCode"))),
            &urn("urn:ngsi-ld:Country:Curacao"),
            failure(),
        );

        let total = report_sink(&sink, unresolved, unresolved_template_diagnostic);

        let reported = sink.diagnostics();
        assert_eq!(total, 2);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].occurrences, 2);
        assert_eq!(reported[0].code, DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable));
        assert!(reported[0].headline.contains("dafifCode"), "{}", reported[0].headline);
        assert!(reported[0].headline.contains("urn:ngsi-ld:Country:Bonaire"), "{}", reported[0].headline);
        assert!(reported[0].headline.contains("kept"), "{}", reported[0].headline);
    }

    #[test]
    fn the_headline_names_the_declaration_the_entity_and_the_dropped_attribute_and_the_causes_carry_the_hint() {
        let sink = RecordingReporter::new();
        let unresolved = UnresolvedTemplates::new();
        unresolved.record(&Sited::new(None, InstanceName::whole(name("codes"))), &urn("urn:ngsi-ld:Sensor:a"), failure());

        report_sink(&sink, unresolved, unresolved_template_diagnostic);

        let reported = sink.diagnostics();
        assert_eq!(
            reported[0].headline,
            "The attribute `codes` template in the mapping document at 'sensor.json5' could not be resolved for `urn:ngsi-ld:Sensor:a`, so attribute `codes` was dropped; the entity itself was kept"
        );
        assert_eq!(reported[0].causes[0], "`{{ codes | split(pat=' ') }}` did not render its value as JSON");
    }

    #[test]
    fn a_template_failing_for_one_item_of_an_each_names_the_instance_it_dropped_apart_from_the_others() {
        let sink = RecordingReporter::new();
        let unresolved = UnresolvedTemplates::new();
        unresolved.record(
            &Sited::new(None, InstanceName::of_item(name("codes"), ItemPosition::of_index(1))),
            &urn("urn:ngsi-ld:Sensor:a"),
            failure(),
        );
        unresolved.record(
            &Sited::new(None, InstanceName::of_item(name("codes"), ItemPosition::of_index(2))),
            &urn("urn:ngsi-ld:Sensor:a"),
            failure(),
        );

        report_sink(&sink, unresolved, unresolved_template_diagnostic);

        let reported = sink.diagnostics();
        assert_eq!(reported.len(), 2);
        assert!(
            reported[0]
                .headline
                .ends_with("so the instance `codes[2]` was dropped; the entity itself was kept"),
            "{}",
            reported[0].headline
        );
    }

    #[test]
    fn a_failing_sub_attribute_is_named_by_its_path_and_the_headline_names_the_attribute_it_dropped() {
        let sink = RecordingReporter::new();
        let unresolved = UnresolvedTemplates::new();
        let error = TemplateError {
            location: TemplateLocation::new(
                Arc::from(Path::new("rel.json5")),
                TemplateSite::Attribute(AttributePath::new(name("hasLeadActor"), vec![name("castSize")], Vec::new())),
            ),
            failure: Box::new(ResolutionFailure::Decode {
                template: TemplateSource::new("{{ n | lower }}"),
                source: serde_json::from_str::<serde_json::Value>("[").unwrap_err(),
            }),
        };
        unresolved.record(&Sited::new(None, InstanceName::whole(name("hasLeadActor"))), &urn("urn:ngsi-ld:Film:A"), error);

        report_sink(&sink, unresolved, unresolved_template_diagnostic);

        assert_eq!(
            sink.diagnostics()[0].headline,
            "The attribute `hasLeadActor.castSize` template in the mapping document at 'rel.json5' could not be resolved for `urn:ngsi-ld:Film:A`, so attribute `hasLeadActor` was dropped; the entity itself was kept"
        );
    }

    #[test]
    fn one_attribute_failing_two_ways_is_named_once_per_way_under_each_ways_code() {
        let sink = RecordingReporter::new();
        let unresolved = UnresolvedTemplates::new();
        let refused = TemplateError {
            location: failure().location,
            failure: Box::new(ResolutionFailure::Unreadable {
                template: TemplateSource::new("{{ codes | split(pat=',') | as_integer }}"),
                refusal: ValueRefusal::unusable(RequiredValue::Integer, "x"),
            }),
        };
        unresolved.record(
            &Sited::new(None, InstanceName::whole(name("codes"))),
            &urn("urn:ngsi-ld:Country:Bonaire"),
            failure(),
        );
        unresolved.record(
            &Sited::new(None, InstanceName::whole(name("codes"))),
            &urn("urn:ngsi-ld:Country:Curacao"),
            refused,
        );

        let total = report_sink(&sink, unresolved, unresolved_template_diagnostic);

        let reported = sink.diagnostics();
        assert_eq!(total, 2);
        assert_eq!(
            reported.iter().map(|diagnostic| (diagnostic.code, diagnostic.occurrences)).collect::<Vec<_>>(),
            [
                (DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable), 1),
                (DiagnosticCode::Extractor(ExtractorCode::NumberUnreadable), 1),
            ]
        );
        assert!(reported[1].causes.iter().any(|cause| cause == "`x` is not an integer"), "{:?}", reported[1]);
    }
}
