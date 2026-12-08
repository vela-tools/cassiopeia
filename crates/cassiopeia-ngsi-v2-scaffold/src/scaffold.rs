use crate::{
    attribute_reading::RuleContext,
    entity_template::entity_template,
    error::ScaffoldError,
    observed_type::ObservedType,
    percent_decoding::PercentDecoding,
    scaffold_note::ScaffoldNote,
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
/// which is meant. `decoding` says whether text values are percent-decoded.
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
    let mut notes = type_notes(named);
    let context = RuleContext { entity_type, naming, decoding };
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

#[cfg(test)]
mod tests {
    use crate::test_cases::{all, type_with_models};
    use cassiopeia_mapping_v5::read::read;
    use pretty_assertions::assert_eq;
    use std::path::Path;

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
