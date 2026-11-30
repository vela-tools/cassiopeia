use crate::stages::entity_template_field::entity_template_field;
use cassiopeia_batch_sink::{counted_example::CountedExample, recurring::Recurring};
use cassiopeia_diagnostic::{
    code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode},
    context_field::ContextField,
    diagnostic::Diagnostic,
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};
use cassiopeia_extractor::{unusable_value::UnusableValue, value_loss::ValueLoss};
use cassiopeia_mapping::reading::required_value::RequiredValue;

/// The code a value its kind cannot hold, or its transformation cannot read, is published under.
///
/// A value that spells no boolean, one that spells no number, one that is no IRI, one that is no
/// URN, a value that is no language map, text that is not JSON, a value that is no JSON object, a
/// value that spells no geometry, a value holding nothing but nulls, text that is no vocab value, and
/// a value that is no text inserted into a URI are different mistakes with different fixes, so each
/// publishes its own code. An integer and a float share one, since both
/// read a number and differ only in its kind.
pub(crate) const fn code(required: RequiredValue) -> DiagnosticCode {
    match required {
        RequiredValue::Boolean => DiagnosticCode::Extractor(ExtractorCode::BooleanUnreadable),
        RequiredValue::Integer | RequiredValue::Float => DiagnosticCode::Extractor(ExtractorCode::NumberUnreadable),
        RequiredValue::Iri => DiagnosticCode::Extractor(ExtractorCode::IriUnreadable),
        RequiredValue::Urn => DiagnosticCode::Extractor(ExtractorCode::UrnUnreadable),
        RequiredValue::LanguageMap => DiagnosticCode::Extractor(ExtractorCode::LanguageMapMisshapen),
        RequiredValue::Json => DiagnosticCode::Extractor(ExtractorCode::JsonTextUnreadable),
        RequiredValue::JsonObject => DiagnosticCode::Extractor(ExtractorCode::ObjectMisshapen),
        RequiredValue::Geometry => DiagnosticCode::Extractor(ExtractorCode::GeometryUnreadable),
        RequiredValue::NonNull => DiagnosticCode::Extractor(ExtractorCode::ValueOnlyNull),
        RequiredValue::Vocab => DiagnosticCode::Extractor(ExtractorCode::VocabUnreadable),
        RequiredValue::UriText => DiagnosticCode::Extractor(ExtractorCode::UriValueNotText),
    }
}

/// The diagnostic naming one declaration whose values its kind could not hold or its transformation
/// could not read.
///
/// One diagnostic per declaration, loss and requirement, however many records lost their value and
/// however many distinct values they carried. The headline names the declaration by its path, beneath
/// the entity of a mapping format v5 document it belongs to, what the declaration lost, the first
/// value, and what the value had to be, because the concise form shows nothing else; the
/// example rides on the headline, which stays outside the diagnostic's identity so it cannot split
/// one group into a line per batch.
pub(crate) fn unusable_value_diagnostic(UnusableValue { attribute, loss, required }: UnusableValue, record: &CountedExample) -> Diagnostic {
    let example = &record.example;
    let headline = match loss {
        ValueLoss::Declaration => format!("Attribute `{attribute}` dropped: `{example}` is not {required}"),
        ValueLoss::LanguageEntry(language) => {
            format!("Attribute `{attribute}` written without its `{language}` entry: `{example}` is not {required}")
        }
        ValueLoss::DatasetId => format!("Attribute `{attribute}` dropped where its `datasetId` gave `{example}`, which is not {required}"),
    };

    DiagnosticBuilder::new(Severity::Warning, code(required), headline)
        .with_optional_context(entity_template_field(&attribute))
        .with_context(ContextField::Attribute(attribute.into_declaration()))
        .with_occurrences(record.occurrences())
        .build()
}

#[cfg(test)]
mod tests {
    use crate::{
        stages::{batch_sink_report::report_sink, unusable_value_report::unusable_value_diagnostic},
        test_reporter::RecordingReporter,
    };
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode},
        context_field::ContextField,
        entity_template_name::EntityTemplateName,
    };
    use cassiopeia_extractor::{unusable_values::UnusableValues, value_loss::ValueLoss};
    use cassiopeia_ir::{entity_site::EntitySite, sited::Sited};
    use cassiopeia_mapping::{document::entity_label::EntityLabel, reading::required_value::RequiredValue, template::item_position::ItemPosition};
    use cassiopeia_ngsi_ld::entity::{attribute::language_key::LanguageKey, attribute_path::AttributePath, name::NameBuf};
    use pretty_assertions::assert_eq;

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).expect("valid name")
    }

    /// The entity the template `models` produced for the item at `index`, counting from zero.
    fn models(index: usize) -> EntitySite {
        EntitySite::new(EntityLabel::new("models").expect("valid label"), Some(ItemPosition::of_index(index)))
    }

    #[test]
    fn an_attribute_of_the_entity_produced_for_an_item_is_named_beneath_the_entity_in_the_headline_and_bare_in_the_context() {
        let sink = RecordingReporter::new();
        let unusable = UnusableValues::new();
        unusable.record(
            Sited::new(Some(models(1)), AttributePath::top_level(name("code"))),
            ValueLoss::Declaration,
            RequiredValue::Iri,
            "not an iri",
        );
        unusable.record(
            Sited::new(Some(models(2)), AttributePath::top_level(name("code"))),
            ValueLoss::Declaration,
            RequiredValue::Iri,
            "also not one",
        );

        let total = report_sink(&sink, unusable, unusable_value_diagnostic);

        let reported = sink.diagnostics();
        assert_eq!(total, 2);
        assert_eq!(reported.len(), 2);
        assert_eq!(reported[0].headline, "Attribute `models[2].code` dropped: `not an iri` is not an IRI");
        assert_eq!(reported[1].headline, "Attribute `models[3].code` dropped: `also not one` is not an IRI");
        // Both items belong to one template, so each carries the template without its item.
        let expected = [
            ContextField::EntityTemplate(EntityTemplateName::new("models")),
            ContextField::Attribute(AttributePath::top_level(name("code"))),
        ];
        assert_eq!(reported[0].defining, expected);
        assert_eq!(reported[1].defining, expected);
    }

    #[test]
    fn a_language_entry_and_a_dataset_id_name_what_they_cost_rather_than_the_whole_attribute() {
        let sink = RecordingReporter::new();
        let unusable = UnusableValues::new();
        unusable.record(
            Sited::new(None, AttributePath::top_level(name("label"))),
            ValueLoss::LanguageEntry(LanguageKey::new("en").unwrap()),
            RequiredValue::LanguageMap,
            "7",
        );
        unusable.record(
            Sited::new(None, AttributePath::new(name("reading"), vec![name("accuracy")], Vec::new())),
            ValueLoss::DatasetId,
            RequiredValue::UriText,
            "an array",
        );

        report_sink(&sink, unusable, unusable_value_diagnostic);

        let headlines: Vec<String> = sink.diagnostics().into_iter().map(|reported| reported.headline).collect();
        assert_eq!(
            headlines,
            [
                "Attribute `label` written without its `en` entry: `7` is not a language map of text keyed by language tag",
                "Attribute `reading.accuracy` dropped where its `datasetId` gave `an array`, which is not text to insert into a URI",
            ]
        );
    }

    #[test]
    fn an_attribute_of_no_entity_is_named_alone_in_the_headline() {
        let sink = RecordingReporter::new();
        let unusable = UnusableValues::new();
        unusable.record(
            Sited::new(None, AttributePath::top_level(name("code"))),
            ValueLoss::Declaration,
            RequiredValue::Iri,
            "not an iri",
        );

        report_sink(&sink, unusable, unusable_value_diagnostic);

        let reported = sink.diagnostics();
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].headline, "Attribute `code` dropped: `not an iri` is not an IRI");
        assert_eq!(reported[0].defining, [ContextField::Attribute(AttributePath::top_level(name("code")))]);
    }

    #[test]
    fn repeats_of_one_vocab_refusal_are_one_diagnostic_naming_the_attribute_the_value_and_the_requirement() {
        let sink = RecordingReporter::new();
        let unusable = UnusableValues::new();
        unusable.record(
            Sited::new(None, AttributePath::new(name("category"), Vec::new(), Vec::new())),
            ValueLoss::Declaration,
            RequiredValue::Iri,
            "not an iri",
        );
        unusable.record(
            Sited::new(None, AttributePath::new(name("category"), Vec::new(), Vec::new())),
            ValueLoss::Declaration,
            RequiredValue::Iri,
            "also not one",
        );

        let total = report_sink(&sink, unusable, unusable_value_diagnostic);

        let reported = sink.diagnostics();
        assert_eq!(total, 2);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].occurrences, 2);
        assert_eq!(reported[0].code, DiagnosticCode::Extractor(ExtractorCode::IriUnreadable));
        assert_eq!(reported[0].headline, "Attribute `category` dropped: `not an iri` is not an IRI");
        assert_eq!(reported[0].defining, [ContextField::Attribute(AttributePath::top_level(name("category")))]);
    }

    #[test]
    fn a_sub_attribute_is_named_by_its_path_in_the_headline_and_the_context() {
        let sink = RecordingReporter::new();
        let unusable = UnusableValues::new();
        unusable.record(
            Sited::new(None, AttributePath::new(name("temperature"), vec![name("label")], Vec::new())),
            ValueLoss::Declaration,
            RequiredValue::LanguageMap,
            "plain text",
        );

        report_sink(&sink, unusable, unusable_value_diagnostic);

        let reported = sink.diagnostics();
        assert_eq!(reported[0].code, DiagnosticCode::Extractor(ExtractorCode::LanguageMapMisshapen));
        assert_eq!(
            reported[0].headline,
            "Attribute `temperature.label` dropped: `plain text` is not a language map of text keyed by language tag"
        );
        assert_eq!(
            reported[0].defining,
            [ContextField::Attribute(AttributePath::new(
                name("temperature"),
                vec![name("label")],
                Vec::new()
            ))]
        );
    }

    #[test]
    fn text_that_is_no_json_and_a_value_that_is_no_json_object_are_each_named_under_their_own_code() {
        let sink = RecordingReporter::new();
        let unusable = UnusableValues::new();
        unusable.record(
            Sited::new(None, AttributePath::new(name("payload"), Vec::new(), Vec::new())),
            ValueLoss::Declaration,
            RequiredValue::Json,
            "{not json",
        );
        unusable.record(
            Sited::new(None, AttributePath::new(name("settings"), Vec::new(), Vec::new())),
            ValueLoss::Declaration,
            RequiredValue::JsonObject,
            "[1,2]",
        );

        report_sink(&sink, unusable, unusable_value_diagnostic);

        let mut named = sink
            .diagnostics()
            .into_iter()
            .map(|diagnostic| (diagnostic.code, diagnostic.headline))
            .collect::<Vec<_>>();
        named.sort_by(|left, right| left.1.cmp(&right.1));
        assert_eq!(
            named,
            [
                (
                    DiagnosticCode::Extractor(ExtractorCode::JsonTextUnreadable),
                    "Attribute `payload` dropped: `{not json` is not JSON".to_owned()
                ),
                (
                    DiagnosticCode::Extractor(ExtractorCode::ObjectMisshapen),
                    "Attribute `settings` dropped: `[1,2]` is not a JSON object".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn a_value_that_is_no_geometry_is_named_under_its_own_code() {
        let sink = RecordingReporter::new();
        let unusable = UnusableValues::new();
        unusable.record(
            Sited::new(None, AttributePath::new(name("location"), Vec::new(), Vec::new())),
            ValueLoss::Declaration,
            RequiredValue::Geometry,
            r#"{"street":"Ring"}"#,
        );

        report_sink(&sink, unusable, unusable_value_diagnostic);

        let reported = sink.diagnostics();
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].code, DiagnosticCode::Extractor(ExtractorCode::GeometryUnreadable));
        assert_eq!(
            reported[0].headline,
            r#"Attribute `location` dropped: `{"street":"Ring"}` is not a GeoJSON geometry"#
        );
    }

    #[test]
    fn each_scalar_and_only_null_requirement_is_reported_under_its_code_naming_the_value_and_the_requirement() {
        for (required, value, code, requirement) in [
            (RequiredValue::Boolean, "maybe", ExtractorCode::BooleanUnreadable, "a boolean"),
            (RequiredValue::Integer, "abc", ExtractorCode::NumberUnreadable, "an integer"),
            (RequiredValue::Float, "x", ExtractorCode::NumberUnreadable, "a number"),
            (RequiredValue::Iri, "not an iri", ExtractorCode::IriUnreadable, "an IRI"),
            (RequiredValue::Urn, "B-12", ExtractorCode::UrnUnreadable, "a URN"),
            (
                RequiredValue::NonNull,
                r#"{"maybe":null}"#,
                ExtractorCode::ValueOnlyNull,
                "a value holding something other than null",
            ),
        ] {
            let unusable = UnusableValues::new();
            let sink = RecordingReporter::new();
            unusable.record(
                Sited::new(None, AttributePath::new(name("count"), Vec::new(), Vec::new())),
                ValueLoss::Declaration,
                required,
                value,
            );

            report_sink(&sink, unusable, unusable_value_diagnostic);

            let reported = sink.diagnostics();
            assert_eq!(reported.len(), 1, "{required}");
            assert_eq!(reported[0].code, DiagnosticCode::Extractor(code), "{required}");
            assert_eq!(reported[0].headline, format!("Attribute `count` dropped: `{value}` is not {requirement}"));
        }
    }
}
