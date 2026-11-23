pub mod attribute;
pub mod conversion;
pub mod conversion_resolution;
pub mod declaration_site;
pub mod document_key;
pub mod entity_members;
pub mod error;
pub mod identity;
pub mod ignored_key;
mod ignored_keys;
pub mod instance_placement;
pub mod mapping;
pub mod mapping_role;
pub mod observation_plan;
pub mod observation_slot;
pub mod observed_at;
pub mod observed_template;
pub mod reading;
mod reserved_names;
pub mod scope;
pub mod source_reads;
pub mod target;
pub mod template;
pub mod template_location;
pub mod template_site;
pub mod transformation;
mod unread_keys;
pub mod value_type_agreement;
pub mod value_type_placement;
pub mod version;

#[cfg(test)]
mod tests {
    use crate::{
        mapping::Mapping,
        template::{run_variables::RunVariables, runner::TemplateRunner, template_input::TemplateInput},
    };
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn the_public_surface_loads_a_mapping_and_reads_its_observed_at() {
        let document = r#"{
            version: "v4",
            dataModel: "dataModel.Environment/AirQualityObserved",
            identity: { entityName: "Station-{{ id }}" },
            attributes: {
                temperature: {
                    source: "{{ temperature }}",
                    properties: { observedAt: { source: "{{ timestamp }}" } },
                },
            },
        }"#;
        let mut runner = TemplateRunner::new();
        let mapping = Mapping::from_json5(document, Path::new("test.json5"), &mut runner).unwrap();

        assert!(mapping.is_temporal());
        let rendered = mapping.observation_plan().observe(
            &runner.resolver(),
            TemplateInput::new(&json!({"timestamp": "2026-04-03T22:00:20Z"}), &RunVariables::none()),
        );
        assert_eq!(rendered.len(), 1);
        assert_eq!(rendered[0].as_ref().ok(), Some(&json!("2026-04-03T22:00:20Z")));
    }
}
