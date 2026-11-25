use cassiopeia_diagnostic::{
    code::{diagnostic_code::DiagnosticCode, expander_code::ExpanderCode},
    context_field::{ContextField, entity_iri},
    diagnostic::Diagnostic,
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};
use cassiopeia_expander::lost_object::{LostObject, LostObjectKey, ObjectLoss};
use cassiopeia_ir::relationship_path::RelationshipPath;
use cassiopeia_ngsi_ld::entity::attribute_path::AttributePath;

/// The code an object left out for `loss` is published under.
const fn code(loss: ObjectLoss) -> DiagnosticCode {
    match loss {
        ObjectLoss::NotAUri => DiagnosticCode::Expander(ExpanderCode::ObjectNotAUri),
        ObjectLoss::NotText => DiagnosticCode::Expander(ExpanderCode::UriValueNotText),
    }
}

/// The one-line summary: the relationship, the first entity, what its object was, and that only the
/// object was left out.
fn headline(LostObjectKey { relationship, loss }: &LostObjectKey, record: &LostObject) -> String {
    match loss {
        ObjectLoss::NotAUri => format!(
            "Relationship `{relationship}` of `{}` names `{}`, which is no URI, so that object was left out",
            record.entity, record.example
        ),
        ObjectLoss::NotText => format!(
            "Relationship `{relationship}` of `{}` inserts {} into an object, which is no text, so that object was left out",
            record.entity, record.example
        ),
    }
}

/// The diagnostic naming one relationship whose objects were left out for one reason.
///
/// One diagnostic per relationship and reason, however many objects were lost: the relationship
/// and the code are the failure, the first entity and what its object was ride on the headline,
/// and the entity is an incidental context field.
pub(crate) fn lost_object_diagnostic(key: LostObjectKey, record: &LostObject) -> Diagnostic {
    let headline = headline(&key, record);
    let entities = entity_iri(&record.entity).map(|first| ContextField::Entities {
        first,
        additional: record.occurrences.get() - 1,
    });
    // The top-level attribute is the context, as for every other attribute-level diagnostic.
    let attribute = match key.relationship {
        RelationshipPath::Flat(attribute) => Some(attribute),
        RelationshipPath::Nested(segments) => segments.into_vec().into_iter().next(),
    }
    .map(|root| ContextField::Attribute(AttributePath::top_level(root)));
    DiagnosticBuilder::new(Severity::Warning, code(key.loss), headline)
        .with_optional_context(attribute)
        .with_optional_context(entities)
        .with_occurrences(record.occurrences)
        .build()
}

#[cfg(test)]
mod tests {
    use crate::{
        stages::{batch_sink_report::report_sink, lost_object_report::lost_object_diagnostic},
        test_reporter::RecordingReporter,
    };
    use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, expander_code::ExpanderCode};
    use cassiopeia_expander::{lost_object::ObjectLoss, lost_objects::LostObjects};
    use cassiopeia_ir::relationship_path::RelationshipPath;
    use cassiopeia_ngsi_ld::entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use pretty_assertions::assert_eq;

    #[test]
    fn each_relationship_and_reason_is_one_diagnostic_naming_the_first_entity_and_object() {
        let sink = LostObjects::new();
        let owner = RelationshipPath::flat(NameBuf::new("owner").unwrap());
        let entity = "urn:ngsi-ld:T:1".parse::<NgsiLdUri>().unwrap();
        sink.record(&owner, ObjectLoss::NotAUri, &entity, "B 12");
        sink.record(&owner, ObjectLoss::NotAUri, &entity, "C 3");
        sink.record(&owner, ObjectLoss::NotText, &entity, "a boolean");
        let reporter = RecordingReporter::new();

        let total = report_sink(&reporter, sink, lost_object_diagnostic);

        let diagnostics = reporter.diagnostics();
        assert_eq!(total, 3);
        assert_eq!(diagnostics.len(), 2);
        assert_eq!(diagnostics[0].code, DiagnosticCode::Expander(ExpanderCode::ObjectNotAUri));
        assert_eq!(
            diagnostics[0].headline,
            "Relationship `owner` of `urn:ngsi-ld:T:1` names `B 12`, which is no URI, so that object was left out"
        );
        assert_eq!(diagnostics[1].code, DiagnosticCode::Expander(ExpanderCode::UriValueNotText));
    }
}
