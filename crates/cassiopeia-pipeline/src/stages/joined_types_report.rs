use cassiopeia_diagnostic::{
    code::{diagnostic_code::DiagnosticCode, resolver_code::ResolverCode},
    context_field::{ContextField, entity_iri},
    diagnostic_builder::DiagnosticBuilder,
    severity::Severity,
};
use cassiopeia_ngsi_ld::{entity::entity_types::EntityTypes, typing::Typing, typings::Typings};
use cassiopeia_reporter::reporter::DiagnosticSink;
use cassiopeia_resolver::{
    types_join::TypesJoin,
    types_joins::{JoinedTypings, TypesJoins},
};

/// How a headline names one typing: its types, and the data models it follows when it follows any.
fn typing_phrase(typing: &Typing) -> String {
    let types = format!("`{}`", typing.types());
    if typing.models().is_empty() {
        return types;
    }
    let models = typing.models().iter().map(|model| format!("`{model}`")).collect::<Vec<_>>().join(", ");
    format!("{types} ({models})")
}

/// The typings a headline names, in order, as a list in prose.
fn typings_phrase(typings: &Typings) -> String {
    let mut phrases: Vec<String> = typings.iter().map(typing_phrase).collect();
    let Some(last) = phrases.pop() else {
        return String::new();
    };
    if phrases.is_empty() {
        last
    } else {
        format!("{} and {last}", phrases.join(", "))
    }
}

/// The types of the one entity the templates of `typings` write, each once, in order.
fn joined_types(typings: &Typings) -> Option<EntityTypes> {
    let mut types = typings.iter().map(Typing::types);
    // The context field owns the types it names, apart from the typings that declare them.
    let mut joined = types.next()?.clone();
    types.for_each(|more| joined.join(more));
    Some(joined)
}

/// The one-line summary: the typings the templates declare, the exemplar id they gave, what the
/// entity is written as, and how many further ids the same templates joined.
///
/// The headline carries the typings and the id because the concise form shows nothing else: the
/// entities travel as a context field, which is only rendered under `-v`.
fn headline(joined: &JoinedTypings) -> String {
    let exemplar = &joined.exemplar;
    let first = format!(
        "Entity templates of {} gave the same id `{}`, so one entity is written with the types and data models of each",
        typings_phrase(&exemplar.typings),
        exemplar.id
    );
    match joined.ids.get() - 1 {
        0 => first,
        1 => format!("{first}; 1 more id was joined the same way"),
        more => format!("{first}; {more} more ids were joined the same way"),
    }
}

/// Names each set of typings that entity templates joined under one id, once, and returns how many
/// ids they joined.
///
/// One diagnostic per set of typings, however many ids the templates joined: the typings and the
/// code are the finding, the exemplar id rides on the headline, and every other id is counted as an
/// occurrence. Each such id is one warning, the same unit the stage's warning total counts in.
pub(crate) fn report_types_joins(sink: &dyn DiagnosticSink, joins: TypesJoins) -> u64 {
    if joins.is_empty() {
        return 0;
    }

    let mut total: u64 = 0;
    for entry in joins.into_entries() {
        let headline = headline(&entry);
        let JoinedTypings {
            exemplar: TypesJoin { id, typings },
            ids,
        } = entry;
        let entities = entity_iri(&id).map(|first| ContextField::Entities {
            first,
            additional: ids.get() - 1,
        });
        sink.report(
            &DiagnosticBuilder::new(Severity::Warning, DiagnosticCode::Resolver(ResolverCode::TypesJoined), headline)
                .with_optional_context(joined_types(&typings).map(ContextField::EntityType))
                .with_optional_context(entities)
                .with_occurrences(ids)
                .build(),
        );
        total = total.saturating_add(ids.get());
    }

    total
}

#[cfg(test)]
mod tests {
    use crate::{stages::joined_types_report::report_types_joins, test_reporter::RecordingReporter};
    use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, resolver_code::ResolverCode};
    use cassiopeia_ngsi_ld::{data_models::DataModels, entity::name::NameBuf, qualified_data_model::QualifiedDataModel, typing::Typing};
    use cassiopeia_reporter::backend::noop::NoopReporter;
    use cassiopeia_resolver::{types_join::TypesJoin, types_joins::TypesJoins};
    use pretty_assertions::assert_eq;
    use std::{str::FromStr, sync::Arc};
    use vec1::Vec1;

    /// The typing of a template of `entity_type` following `models`.
    fn typing(entity_type: &str, models: &[&str]) -> Arc<Typing> {
        let models = Vec1::try_from_vec(models.iter().map(|model| QualifiedDataModel::from_str(model).unwrap()).collect())
            .map(DataModels::from)
            .unwrap_or_default();
        Arc::new(Typing::new(NameBuf::new(entity_type).unwrap().into(), models))
    }

    fn join(id: &str, typings: &[Arc<Typing>]) -> TypesJoin {
        TypesJoin {
            id: format!("urn:ngsi-ld:Place:{id}").parse().unwrap(),
            typings: typings.iter().map(Arc::clone).collect(),
        }
    }

    #[test]
    fn an_empty_tally_says_nothing_and_counts_nothing() {
        assert_eq!(report_types_joins(&NoopReporter::new(), TypesJoins::new()), 0);
    }

    #[test]
    fn one_joined_id_names_the_typings_of_each_template_and_the_id() {
        let sink = RecordingReporter::new();
        let mut joins = TypesJoins::new();
        joins.record(join("a", &[typing("Building", &["dataModel.Building/Building"]), typing("Venue", &[])]));

        let total = report_types_joins(&sink, joins);

        let reported = sink.diagnostics();
        assert_eq!(total, 1);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].code, DiagnosticCode::Resolver(ResolverCode::TypesJoined));
        assert_eq!(reported[0].code.to_string(), "resolver-types-joined");
        assert_eq!(
            reported[0].headline,
            "Entity templates of `Building` (`dataModel.Building/Building`) and `Venue` gave the same id `urn:ngsi-ld:Place:a`, so one entity is written with the types and data models of each"
        );
        assert_eq!(reported[0].occurrences, 1);
    }

    #[test]
    fn many_ids_joined_by_the_same_templates_are_one_diagnostic_naming_the_lowest_and_counting_the_rest() {
        let sink = RecordingReporter::new();
        let mut joins = TypesJoins::new();
        let (shop, venue, hall) = (typing("Shop", &[]), typing("Venue", &[]), typing("Hall", &[]));
        for id in ["c", "a", "b"] {
            joins.record(join(id, &[Arc::clone(&shop), Arc::clone(&venue), Arc::clone(&hall)]));
        }

        let total = report_types_joins(&sink, joins);

        let reported = sink.diagnostics();
        assert_eq!(total, 3);
        assert_eq!(reported[0].occurrences, 3);
        assert_eq!(
            reported[0].headline,
            "Entity templates of `Shop`, `Venue` and `Hall` gave the same id `urn:ngsi-ld:Place:a`, so one entity is written with the types and data models of each; 2 more ids were joined the same way"
        );
    }

    #[test]
    fn one_further_joined_id_is_named_in_the_singular() {
        let sink = RecordingReporter::new();
        let mut joins = TypesJoins::new();
        let (shop, venue) = (typing("Shop", &[]), typing("Venue", &[]));
        joins.record(join("a", &[Arc::clone(&shop), Arc::clone(&venue)]));
        joins.record(join("b", &[shop, venue]));

        report_types_joins(&sink, joins);

        assert!(sink.diagnostics()[0].headline.ends_with("; 1 more id was joined the same way"));
    }
}
