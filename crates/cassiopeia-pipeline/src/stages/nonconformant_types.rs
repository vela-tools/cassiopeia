use crate::stages::validation_decision::WarnReason;
use cassiopeia_diagnostic::{
    code::{diagnostic_code::DiagnosticCode, schema_code::SchemaCode},
    context_field::{ContextField, entity_iri},
    diagnostic_builder::DiagnosticBuilder,
    schema_label::SchemaLabel,
    severity::Severity,
};
use cassiopeia_ngsi_ld::entity::{NgsiLdEntity, entity_types::EntityTypes, ngsi_ld_uri::NgsiLdUri};
use cassiopeia_reporter::reporter::DiagnosticSink;
use cassiopeia_validator::schema_location::SchemaLocation;
use indexmap::IndexMap;
use std::{num::NonZeroU64, sync::Arc};

/// What one group of warnings is about: why, the entity type, and the schema checked against, or
/// `None` for a schema that could not be used, which the failure does not tell apart.
type WarnedKey = (WarnReason, EntityTypes, Option<Arc<SchemaLocation>>);

/// What one warned (reason, type, schema) group has accounted for.
struct WarnedType {
    /// The first entity warned about under this group, so the report can point at a real offender.
    exemplar: NgsiLdUri,
    /// The entity counted last under this group. A series run checks each record of an entity on its
    /// own, and the records of one entity arrive in a row, so a record of the entity counted last
    /// adds nothing to the count.
    latest: NgsiLdUri,
    /// How many entities were warned about.
    occurrences: NonZeroU64,
}

/// Whether a warned record counted a new entity under its reason, type and schema.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WarnedEntity {
    /// The record is the first warned about of its entity, which now counts as one more warning.
    New,
    /// The record belongs to the entity warned about last, which already counted.
    Repeated,
}

/// The entity types a run warned about, grouped by why and by the schema checked against.
///
/// Relaxed validation deliberately asks for no per-entity diagnostics, so there is nothing to report
/// beyond the type, the schema and the reason, which is exactly the grouping a reader wants anyway:
/// an entity is checked against the schema of every data model it follows, and each schema's failure
/// stands on its own. Each group counts entities, not records: a series run checks each record of an
/// entity on its own, and the count names how many of the entities the run writes were warned about.
/// A repeat costs one hash probe and one comparison, and only a new entity clones an identifier.
///
/// The map is an [`IndexMap`] so a run over the same source reports its types in the same order
/// every time.
#[derive(Default)]
pub(crate) struct NonconformantTypes {
    entries: IndexMap<WarnedKey, WarnedType>,
}

impl NonconformantTypes {
    /// Opens an empty sink.
    pub(crate) fn new() -> NonconformantTypes {
        NonconformantTypes::default()
    }

    /// Records one warned record under each of the reasons and schemas `warnings` holds, and its type,
    /// counting its entity in each group unless the record belongs to the entity counted last there.
    /// The records of one entity arrive in a row, as the store emits them, so each entity counts once
    /// per group, and the record is new when it is new in any group: an entity warned about under
    /// several schemas is still one warned entity.
    pub(crate) fn record<'a>(
        &mut self,
        warnings: impl IntoIterator<Item = (WarnReason, Option<&'a Arc<SchemaLocation>>)>,
        entity: &NgsiLdEntity,
    ) -> WarnedEntity {
        warnings
            .into_iter()
            .map(|(reason, schema)| self.record_one(reason, schema, entity))
            .fold(WarnedEntity::Repeated, |all, one| match (all, one) {
                (WarnedEntity::Repeated, WarnedEntity::Repeated) => WarnedEntity::Repeated,
                (WarnedEntity::New, _) | (_, WarnedEntity::New) => WarnedEntity::New,
            })
    }

    /// Records one warned record under one reason, type and schema.
    fn record_one(&mut self, reason: WarnReason, schema: Option<&Arc<SchemaLocation>>, entity: &NgsiLdEntity) -> WarnedEntity {
        // The probe owns its key; the schema is shared, so only the types are copied.
        let key = (reason, entity.entity_type.clone(), schema.map(Arc::clone));
        if let Some(warned) = self.entries.get_mut(&key) {
            if warned.latest == entity.id {
                return WarnedEntity::Repeated;
            }
            // The entry outlives the borrowed entity, so it keeps its own copy of the id.
            warned.latest = entity.id.clone();
            warned.occurrences = warned.occurrences.saturating_add(1);
            return WarnedEntity::New;
        }

        // A group seen for the first time keeps the probe as its key, and the exemplar and the latest
        // id must outlive the borrowed entity.
        self.entries.insert(
            key,
            WarnedType {
                exemplar: entity.id.clone(),
                latest: entity.id.clone(),
                occurrences: NonZeroU64::MIN,
            },
        );
        WarnedEntity::New
    }

    /// Whether nothing was warned about.
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Reports one diagnostic per (reason, type, schema), each naming an exemplar and carrying its
    /// count.
    pub(crate) fn report(self, sink: &dyn DiagnosticSink) {
        for ((reason, entity_type, schema), warned) in self.entries {
            let count = warned.occurrences.get();
            sink.report(
                &DiagnosticBuilder::new(
                    Severity::Warning,
                    DiagnosticCode::Schema(code_of(reason)),
                    headline(reason, count, &entity_type, schema.as_deref(), &warned.exemplar),
                )
                .with_context(ContextField::EntityType(entity_type))
                .with_optional_context(schema.map(|schema| ContextField::Schema(SchemaLabel::new(&schema.to_string()))))
                .with_optional_context(entity_iri(&warned.exemplar).map(|first| ContextField::Entities {
                    first,
                    additional: count.saturating_sub(1),
                }))
                .with_occurrences(warned.occurrences)
                .build(),
            );
        }
    }
}

/// The code one warning reason is published under.
const fn code_of(reason: WarnReason) -> SchemaCode {
    match reason {
        WarnReason::SchemaAbsent => SchemaCode::Absent,
        WarnReason::Nonconformant => SchemaCode::Nonconformant,
        WarnReason::SchemaUnusable => SchemaCode::Unusable,
    }
}

/// The sentence one warned group renders as, naming `schema` when the group has one.
fn headline(reason: WarnReason, count: u64, entity_type: &EntityTypes, schema: Option<&SchemaLocation>, exemplar: &NgsiLdUri) -> String {
    let schema = schema.map_or_else(|| "their schema".to_owned(), |schema| schema.phrase().to_string());
    match reason {
        WarnReason::SchemaAbsent => format!("{count} '{entity_type}' entities were not validated: {schema} does not exist (first: {exemplar})"),
        WarnReason::Nonconformant => format!("{count} '{entity_type}' entities do not conform to {schema} (first: {exemplar})"),
        WarnReason::SchemaUnusable => format!("{count} '{entity_type}' entities could not be validated: their schema is unusable (first: {exemplar})"),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        stages::{
            nonconformant_types::{NonconformantTypes, WarnedEntity},
            validation_decision::WarnReason,
        },
        test_reporter::RecordingReporter,
    };
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, schema_code::SchemaCode},
        context_field::ContextField,
        schema_label::SchemaLabel,
    };
    use cassiopeia_ngsi_ld::{
        entity::{NgsiLdEntity, name::NameBuf, ngsi_ld_uri::NgsiLdUri},
        qualified_data_model::QualifiedDataModel,
    };
    use cassiopeia_reporter::backend::noop::NoopReporter;
    use cassiopeia_validator::schema_location::SchemaLocation;
    use pretty_assertions::assert_eq;
    use std::{path::PathBuf, str::FromStr, sync::Arc};

    fn entity(entity_type: &str, id: &str) -> NgsiLdEntity {
        NgsiLdEntity::new(id.parse::<NgsiLdUri>().unwrap(), NameBuf::new(entity_type).unwrap().into())
    }

    /// The schema file `file` at the folder root.
    fn folder(file: &str) -> Arc<SchemaLocation> {
        Arc::new(SchemaLocation::Folder(PathBuf::from(file)))
    }

    /// The schema of the Smart Data Model `model`.
    fn of_model(model: &str) -> Arc<SchemaLocation> {
        let model = QualifiedDataModel::from_str(model).unwrap();
        let path = PathBuf::from(format!("/schemas/{model}.json"));
        Arc::new(SchemaLocation::Model { model, path })
    }

    /// Records `entity` as warned about for `reason` under `schema` alone.
    fn record(sink: &mut NonconformantTypes, reason: WarnReason, schema: &Arc<SchemaLocation>, entity: &NgsiLdEntity) -> WarnedEntity {
        sink.record([(reason, Some(schema))], entity)
    }

    #[test]
    fn a_fresh_sink_holds_nothing() {
        assert!(NonconformantTypes::new().is_empty());
    }

    #[test]
    fn entities_of_one_type_and_reason_collapse_into_one_group() {
        let mut sink = NonconformantTypes::new();
        let schema = folder("/schemas/AirQualityObserved.json");
        for index in 0..1000 {
            record(
                &mut sink,
                WarnReason::Nonconformant,
                &schema,
                &entity("AirQualityObserved", &format!("urn:ngsi-ld:AirQualityObserved:ES-{index}")),
            );
        }

        assert_eq!(sink.entries.len(), 1);
        let warned = sink.entries.values().next().expect("a group");
        assert_eq!(warned.occurrences.get(), 1000);
        assert_eq!(warned.exemplar.to_string(), "urn:ngsi-ld:AirQualityObserved:ES-0");
    }

    #[test]
    fn the_records_of_one_entity_in_a_row_count_as_one_entity() {
        let mut sink = NonconformantTypes::new();
        let schema = folder("/schemas/TropicalCyclone.json");
        let recorded: Vec<WarnedEntity> = ["1", "1", "1", "2", "2"]
            .iter()
            .map(|id| {
                record(
                    &mut sink,
                    WarnReason::SchemaAbsent,
                    &schema,
                    &entity("TropicalCyclone", &format!("urn:ngsi-ld:TropicalCyclone:{id}")),
                )
            })
            .collect();

        assert_eq!(
            recorded,
            [
                WarnedEntity::New,
                WarnedEntity::Repeated,
                WarnedEntity::Repeated,
                WarnedEntity::New,
                WarnedEntity::Repeated
            ]
        );
        let warned = sink.entries.values().next().expect("a group");
        assert_eq!(warned.occurrences.get(), 2);
        assert_eq!(warned.exemplar.to_string(), "urn:ngsi-ld:TropicalCyclone:1");
    }

    #[test]
    fn a_different_reason_or_type_is_a_different_group() {
        let mut sink = NonconformantTypes::new();
        let schema = folder("/schemas/A.json");
        record(&mut sink, WarnReason::Nonconformant, &schema, &entity("A", "urn:ngsi-ld:A:1"));
        record(&mut sink, WarnReason::SchemaAbsent, &schema, &entity("A", "urn:ngsi-ld:A:2"));
        record(&mut sink, WarnReason::Nonconformant, &schema, &entity("B", "urn:ngsi-ld:B:1"));
        sink.record([(WarnReason::SchemaUnusable, None)], &entity("A", "urn:ngsi-ld:A:3"));

        assert_eq!(sink.entries.len(), 4);
    }

    #[test]
    fn two_schemas_of_one_type_are_two_warnings_each_naming_its_schema() {
        static REPORTER: RecordingReporter = RecordingReporter::new();
        let mut sink = NonconformantTypes::new();
        let building = of_model("dataModel.Building/Building");
        let saref = of_model("dataModel.S4BLDG/Building");
        record(&mut sink, WarnReason::Nonconformant, &building, &entity("Building", "urn:ngsi-ld:Building:1"));
        record(&mut sink, WarnReason::Nonconformant, &saref, &entity("Building", "urn:ngsi-ld:Building:2"));

        sink.report(&REPORTER);

        let diagnostics = REPORTER.diagnostics();
        assert_eq!(diagnostics.len(), 2);
        for (diagnostic, model) in diagnostics.iter().zip(["dataModel.Building/Building", "dataModel.S4BLDG/Building"]) {
            assert_eq!(diagnostic.code, DiagnosticCode::Schema(SchemaCode::Nonconformant));
            assert!(diagnostic.defining.contains(&ContextField::Schema(SchemaLabel::new(model))), "{model}");
            assert!(diagnostic.headline.contains(&format!("the schema of '{model}'")), "{}", diagnostic.headline);
        }
    }

    #[test]
    fn an_entity_warned_about_under_two_schemas_is_one_warned_entity() {
        let mut sink = NonconformantTypes::new();
        let building = of_model("dataModel.Building/Building");
        let saref = of_model("dataModel.S4BLDG/Building");
        let both = [(WarnReason::Nonconformant, Some(&building)), (WarnReason::Nonconformant, Some(&saref))];

        let first = sink.record(both, &entity("Building", "urn:ngsi-ld:Building:1"));
        let again = sink.record(both, &entity("Building", "urn:ngsi-ld:Building:1"));
        let partly_new = sink.record(
            [(WarnReason::Nonconformant, Some(&building)), (WarnReason::SchemaAbsent, Some(&saref))],
            &entity("Building", "urn:ngsi-ld:Building:1"),
        );

        assert_eq!([first, again, partly_new], [WarnedEntity::New, WarnedEntity::Repeated, WarnedEntity::New]);
        assert_eq!(sink.entries.len(), 3);
    }

    #[test]
    fn reporting_an_empty_sink_says_nothing() {
        NonconformantTypes::new().report(&NoopReporter::new());
    }
}
