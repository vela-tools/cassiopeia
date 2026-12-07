use crate::{
    attribute_reading::RuleContext,
    entity_template::entity_template,
    error::ScaffoldError,
    observed_type::ObservedType,
    percent_decoding::PercentDecoding,
    scaffold_note::ScaffoldNote,
    scaffolded_mapping::ScaffoldedMapping,
    type_naming::{NamedType, TypeNaming},
};
use cassiopeia_mapping::{
    document::{entity_label::EntityLabel, mapping_document::MappingDocument},
    template::template_namespaces::TemplateNamespaces,
};
use cassiopeia_mapping_v5::{print::print, read::read};
use cassiopeia_ngsi_ld::{entity::entity_types::EntityTypes, qualified_data_model::QualifiedDataModel};
use cassiopeia_ngsi_v2::entity::entity_type::EntityType;
use indexmap::IndexMap;
use std::path::PathBuf;
use vec1::Vec1;

/// The first mapping of the NGSI-v2 entity type `observed` describes: one entity template, labelled
/// after the NGSI-LD type name its entities are written as, whose attributes follow the conversion
/// rules, printed as mapping format v5.
///
/// `naming` names every known type, the one written for among them, since a relationship points at
/// the entity another type's own mapping writes. `data_models` are the Smart Data Models of the type
/// name, which a note lists and the mapping binds none of, since a name alone does not say which is
/// meant. `decoding` says whether text values are percent-decoded.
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
    data_models: &[QualifiedDataModel],
    decoding: PercentDecoding,
) -> Result<ScaffoldedMapping, ScaffoldError> {
    let entity_type = observed.entity_type();
    let named = naming.get(entity_type).ok_or_else(|| ScaffoldError::Unnamed {
        entity_type: entity_type.clone(),
    })?;
    let mut notes = type_notes(entity_type, named);
    let context = RuleContext { entity_type, naming, decoding };
    let template = entity_template(context, observed, &named.name, &mut notes)?;
    if !data_models.is_empty() {
        notes.push(ScaffoldNote::DataModels {
            entity_type: entity_type.clone(),
            models: data_models.to_vec(),
        });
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
    // The mapping names its type apart from the naming of every known type.
    Ok(ScaffoldedMapping::new(EntityTypes::from(Vec1::new(named.name.clone())), text, notes))
}

/// The notes on the type name `named` gives `entity_type`.
fn type_notes(entity_type: &EntityType, named: &NamedType) -> Vec<ScaffoldNote> {
    // Each note names the type and its name apart from the naming that keeps them.
    match &named.collided_with {
        Some(first) => vec![ScaffoldNote::TypeCollided {
            entity_type: entity_type.clone(),
            first: first.clone(),
            written: named.name.clone(),
        }],
        None if named.repaired => vec![ScaffoldNote::TypeRepaired {
            entity_type: entity_type.clone(),
            written: named.name.clone(),
        }],
        None => Vec::new(),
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
