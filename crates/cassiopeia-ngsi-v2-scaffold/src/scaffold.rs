use crate::{
    attribute_reading::RuleContext,
    coverage::Coverage,
    entity_template::entity_template,
    error::ScaffoldError,
    observed_type::ObservedType,
    percent_decoding::PercentDecoding,
    scaffold_note::{ScaffoldNote, Unsampled},
    scaffolded_mapping::ScaffoldedMapping,
    type_naming::{NamedType, TypeNameOrigin, TypeNaming},
    type_notes::TypeNotes,
};
use cassiopeia_mapping::{
    document::{entity_label::EntityLabel, mapping_document::MappingDocument},
    template::template_namespaces::TemplateNamespaces,
};
use cassiopeia_mapping_v5::{print::print, read::read};
use cassiopeia_ngsi_ld::{entity::entity_types::EntityTypes, qualified_data_model::QualifiedDataModel};
use indexmap::IndexMap;
use std::path::PathBuf;
use vec1::Vec1;

/// The first mapping of the NGSI-v2 entity type `observed` describes: one entity template, labelled
/// after the NGSI-LD type name its entities are written as, whose attributes follow the conversion
/// rules, printed as mapping format v5.
///
/// `naming` names every known type, the one written for among them, since a relationship points at
/// the entity another type's own mapping writes. `catalog` holds the Smart Data Models known: a note
/// lists those of the type name, and the mapping binds none of them, since a name alone does not say
/// which is meant. `decoding` says whether text values are percent-decoded. Where the broker's
/// listing counts more entities of the type than were folded, or none was, a note says what the
/// mapping is written from.
///
/// The mapping is printed and read back before it is given, and the two must be equal, so a mapping
/// that does not load is never written.
///
/// # Errors
/// Returns [`ScaffoldError::Unnamed`] when `naming` does not name the type, and every other
/// [`ScaffoldError`] for a mapping that does not load as printed, which the rules never write.
pub fn scaffold(
    observed: &ObservedType,
    naming: &TypeNaming,
    catalog: &[QualifiedDataModel],
    decoding: PercentDecoding,
) -> Result<ScaffoldedMapping, ScaffoldError> {
    let entity_type = observed.entity_type();
    // Each error names the type apart from the observation it was read from.
    let named = naming.get(entity_type).ok_or_else(|| ScaffoldError::Unnamed {
        entity_type: entity_type.clone(),
    })?;
    let coverage = observed.coverage();
    let mut notes = type_notes(named);
    notes.extend(coverage_note(observed, coverage));
    let context = RuleContext {
        entity_type,
        naming,
        decoding,
        coverage,
    };
    let template = entity_template(context, observed, &named.name, &mut notes)?;
    // The note lists the models apart from the catalog they were found in.
    let models: Vec<QualifiedDataModel> = catalog.iter().filter(|model| model.names(&named.name)).cloned().collect();
    if !models.is_empty() {
        notes.push(ScaffoldNote::DataModels { models });
    }
    let mut entities = IndexMap::with_capacity(1);
    entities.insert(EntityLabel::spelled_from(named.name.as_str()), template);
    let document = MappingDocument::new(TemplateNamespaces::Entities, entities);
    let text = print(&document).map_err(|source| ScaffoldError::Print {
        entity_type: entity_type.clone(),
        source,
    })?;
    let read_back = read(&text, &PathBuf::from(format!("{}.json5", named.name))).map_err(|source| ScaffoldError::Load {
        entity_type: entity_type.clone(),
        source: Box::new(source),
    })?;
    if read_back != document {
        return Err(ScaffoldError::ReadBackDiffers {
            entity_type: entity_type.clone(),
        });
    }
    Ok(ScaffoldedMapping::new(
        // The mapping names its type apart from the naming of every known type.
        EntityTypes::from(Vec1::new(named.name.clone())),
        text,
        // The notes name the type apart from the observation, which the caller may drop before
        // reading them.
        TypeNotes::new(entity_type.clone(), notes),
    ))
}

/// The notes on the type name `named`.
fn type_notes(named: &NamedType) -> Vec<ScaffoldNote> {
    // Each note names the type and its name apart from the naming that keeps them.
    match &named.origin {
        TypeNameOrigin::Kept => Vec::new(),
        TypeNameOrigin::Repaired => vec![ScaffoldNote::TypeRepaired { written: named.name.clone() }],
        TypeNameOrigin::Collided(first) => vec![ScaffoldNote::TypeCollided {
            first: first.clone(),
            written: named.name.clone(),
        }],
    }
}

/// The note on how many entities of the type `observed` describes the mapping is written from, of
/// `coverage`, when the broker's listing counts more than were folded: a type nothing of which was
/// sampled is one no request could ask for alone, as the caller that sampled found, or one the broker
/// served no entity of when asked.
fn coverage_note(observed: &ObservedType, coverage: Coverage) -> Option<ScaffoldNote> {
    match coverage {
        Coverage::Whole => None,
        Coverage::Partial { sampled, counted } => Some(ScaffoldNote::PartlySampled { sampled, counted }),
        Coverage::ListingAlone => Some(ScaffoldNote::NothingSampled {
            reason: observed
                .unaskable()
                // The note owns its reason, as every note owns what it names: notes outlive the
                // observation.
                .map_or(Unsampled::NoneServed, |reason| Unsampled::Unaskable(reason.clone())),
        }),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        listed_cases::{partly_sampled_type, type_served_no_entity, type_with_a_comma},
        scaffold_note::{ScaffoldNote, Unsampled},
        test_cases::{all, type_with_models},
    };
    use cassiopeia_mapping_v5::read::read;
    use cassiopeia_ngsi_ld::entity::type_name::TypeName;
    use cassiopeia_ngsi_v2::selection::entity_type_name::EntityTypeNameError;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn a_type_the_listing_counts_more_entities_of_says_how_many_were_sampled() {
        assert_eq!(
            partly_sampled_type().scaffolded().mapping.notes().notes(),
            [ScaffoldNote::PartlySampled { sampled: 2, counted: 12 }]
        );
    }

    #[test]
    fn a_type_with_a_comma_is_written_from_the_listing_with_one_coverage_note() {
        let scaffolded = type_with_a_comma().scaffolded();

        assert_eq!(scaffolded.label, "A_B");
        assert_eq!(scaffolded.member("type"), Some(&json!("A_B")));
        assert_eq!(scaffolded.member("n"), Some(&json!({"value": "{{ attributes.n.value }}"})));
        assert_eq!(scaffolded.member("refDevice"), Some(&json!({"value": "{{ attributes.refDevice.value }}"})));
        assert_eq!(
            scaffolded.mapping.notes().notes(),
            [
                ScaffoldNote::TypeRepaired {
                    written: TypeName::new("A_B").unwrap()
                },
                ScaffoldNote::NothingSampled {
                    reason: Unsampled::Unaskable(EntityTypeNameError::Comma { name: "A,B".into() })
                },
            ]
        );
    }

    #[test]
    fn a_type_the_broker_served_no_entity_of_says_so() {
        let scaffolded = type_served_no_entity().scaffolded();

        assert_eq!(scaffolded.attributes(), ["n"]);
        assert_eq!(
            scaffolded.mapping.notes().notes(),
            [ScaffoldNote::NothingSampled { reason: Unsampled::NoneServed }]
        );
    }

    #[test]
    fn a_model_of_the_types_name_is_suggested() {
        let scaffolded = type_with_models().scaffolded();

        assert_eq!(
            scaffolded.notes(),
            ["`AirQualityObserved`: Smart Data Models of its name, which dataModel could name: `dataModel.Environment/AirQualityObserved`"]
        );
        assert_eq!(
            type_with_models().with_models(&["dataModel.Weather/WeatherObserved"]).scaffolded().notes(),
            Vec::<String>::new()
        );
        assert_eq!(scaffolded.member("dataModel"), None);
    }

    #[test]
    fn the_template_prints_as_format_v5_and_loads() {
        for case in all() {
            let scaffolded = case.scaffolded();

            assert!(
                read(scaffolded.mapping.text(), Path::new("scaffolded.json5")).is_ok(),
                "{}",
                scaffolded.mapping.text()
            );
        }
    }
}
