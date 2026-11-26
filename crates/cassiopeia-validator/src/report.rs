use crate::schema_location::SchemaLocation;
use cassiopeia_ngsi_ld::entity::{entity_types::EntityTypes, ngsi_ld_uri::NgsiLdUri};
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

/// The failures of a single entity against one of its schemas, in jsonschema's list output format.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationReportEntry {
    /// The failing entity's identifier.
    pub entity_id: NgsiLdUri,
    /// The failing entity's type.
    pub entity_type: EntityTypes,
    /// The schema it failed: the model's identifier for the schema of a Smart Data Model, and the
    /// schema file's path otherwise. It is shared with the check that found the failure.
    pub schema: Arc<SchemaLocation>,
    /// The jsonschema list-format evaluation output for this entity.
    pub evaluation: Value,
}

/// A full validation report, suitable for writing to disk.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationReport {
    /// How many entities were checked.
    pub total_entities: u64,
    /// How many of them failed.
    pub failed_entities: u64,
    /// One entry per schema a failing entity failed.
    pub failures: Vec<ValidationReportEntry>,
}

#[cfg(test)]
mod tests {
    use crate::{
        report::{ValidationReport, ValidationReportEntry},
        schema_location::SchemaLocation,
    };
    use cassiopeia_ngsi_ld::{
        entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri},
        qualified_data_model::QualifiedDataModel,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::{path::PathBuf, str::FromStr, sync::Arc};

    fn entry() -> ValidationReportEntry {
        ValidationReportEntry {
            entity_id: "urn:ngsi-ld:Sensor:1".parse::<NgsiLdUri>().unwrap(),
            entity_type: NameBuf::new("Sensor").unwrap().into(),
            schema: Arc::new(SchemaLocation::Model {
                model: QualifiedDataModel::from_str("dataModel.Device/Sensor").unwrap(),
                path: PathBuf::from("/schemas/dataModel.Device/Sensor.json"),
            }),
            evaluation: json!({ "valid": false }),
        }
    }

    #[test]
    fn an_entry_serializes_its_id_and_type_as_strings_under_camel_case_keys() {
        let value = serde_json::to_value(entry()).unwrap();

        assert_eq!(value["entityId"], Value::String("urn:ngsi-ld:Sensor:1".to_string()));
        assert_eq!(value["entityType"], Value::String("Sensor".to_string()));
    }

    #[test]
    fn an_entry_names_the_schema_of_a_model_by_the_model() {
        assert_eq!(serde_json::to_value(entry()).unwrap()["schema"], json!("dataModel.Device/Sensor"));
    }

    #[test]
    fn a_report_counts_its_entities_and_carries_its_failures() {
        let report = ValidationReport {
            total_entities: 10,
            failed_entities: 1,
            failures: vec![entry()],
        };
        let value = serde_json::to_value(report).unwrap();

        assert_eq!(value["totalEntities"], 10);
        assert_eq!(value["failedEntities"], 1);
        assert_eq!(value["failures"].as_array().unwrap().len(), 1);
    }
}
