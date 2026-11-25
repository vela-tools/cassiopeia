//! The URI templates a v4 document's identifiers and relationship objects lower to.
//!
//! v4 builds every identifier as `urn:ngsi-ld:<Type>:<name>`, where `<name>` is the resolved
//! template cleaned as a whole by the `ascii_id` filter, and absent when the cleaned name is empty.
//! A URI template reproduces it as the literal prefix followed by a filter section that cleans the
//! joined templates, which renders nothing exactly when v4 named no entity.

use cassiopeia_mapping::{
    document::entity_label::EntityLabel,
    template::{
        TemplateSource,
        filter::direct_filter::DirectFilter,
        template_namespaces::TemplateNamespaces,
        uri::{
            filter_section::FilterSection,
            insertion::Insertion,
            uri_part::UriPart,
            uri_template::{UriForm, UriTemplate},
        },
    },
};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use cassiopeia_uri_template::uri_text::UriText;
use serde_json::Value as JsonValue;
use vec1::{Vec1, vec1};

/// The part a v4 identifier of the entity type `entity_type` starts with: the literal
/// `urn:ngsi-ld:<Type>:`, written exactly as `urn-rs` builds it.
///
/// A type name that is no URI text, one holding a letter outside ASCII, is inserted raw, so every
/// identifier built with it is refused for each record as v4 refuses it, rather than the mapping when
/// it loads.
fn prefix(entity_type: &NameBuf) -> UriPart {
    let text = format!("urn:ngsi-ld:{entity_type}:");
    match UriText::new(text.as_str()) {
        Ok(literal) => UriPart::Literal(literal),
        Err(_) => UriPart::Expression {
            template: TemplateSource::new(text),
            insertion: Insertion::Raw,
        },
    }
}

/// The composite of the prefix of `entity_type` followed by `part`, reading `namespaces`.
fn after_prefix(entity_type: &NameBuf, part: UriPart, namespaces: TemplateNamespaces) -> UriTemplate {
    UriTemplate::new(UriForm::Composite(Vec1::from_vec_push(vec![prefix(entity_type)], part)), namespaces)
}

/// The identifier v4 builds for an entity of `entity_type` named by `templates`, joined and cleaned
/// as a whole: `urn:ngsi-ld:<Type>:{% filter ascii_id %}…{% endfilter %}`. The templates are the
/// document author's, read as v4 reads them.
#[must_use]
pub(crate) fn cleaned_identifier(entity_type: &NameBuf, templates: Vec1<TemplateSource>) -> UriTemplate {
    after_prefix(
        entity_type,
        UriPart::Section(FilterSection::new(DirectFilter::AsciiId, templates)),
        TemplateNamespaces::V4,
    )
}

/// The identifier v4 builds for an entity of `entity_type` named by one token of a list
/// relationship's source, bound as `item`: `urn:ngsi-ld:<Type>:{{ item | ascii_id }}`. A token that
/// cleans to nothing names no entity.
#[must_use]
pub(crate) fn item_identifier(entity_type: &NameBuf) -> UriTemplate {
    after_prefix(
        entity_type,
        UriPart::Expression {
            template: TemplateSource::new("{{ item | ascii_id }}"),
            insertion: Insertion::Encoded,
        },
        TemplateNamespaces::Entities,
    )
}

/// The link to the entity, or entities, the template labelled `label` produces for a record:
/// `{{ ids.<label> }}`.
#[must_use]
pub(crate) fn link_to(label: &EntityLabel) -> UriTemplate {
    UriTemplate::new(
        UriForm::Whole(TemplateSource::new(format!("{{{{ ids.{label} }}}}"))),
        TemplateNamespaces::Entities,
    )
}

/// The templates a v4 relationship `source` joins into its object's name, or `None` when it
/// declares none: one per part of a list, a part that is not text written as its JSON text, and a
/// source that is neither text nor a list as its JSON text.
#[must_use]
pub(crate) fn source_templates(source: Option<&JsonValue>) -> Option<Vec1<TemplateSource>> {
    match source? {
        JsonValue::String(text) => Some(vec1![TemplateSource::new(text.as_str())]),
        JsonValue::Array(parts) => Vec1::try_from_vec(
            parts
                .iter()
                .map(|part| match part {
                    JsonValue::String(text) => TemplateSource::new(text.as_str()),
                    other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_) | JsonValue::Object(_)) => {
                        TemplateSource::new(other.to_string())
                    }
                })
                .collect(),
        )
        .ok(),
        other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Object(_)) => Some(vec1![TemplateSource::new(other.to_string())]),
    }
}

#[cfg(test)]
mod tests {
    use crate::lowering::uri_lowering::cleaned_identifier;
    use cassiopeia_mapping::{
        template::{TemplateSource, run_variables::RunVariables, runner::TemplateRunner, template_input::TemplateInput},
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::entity::name::NameBuf;
    use cassiopeia_uri_template::rendered_uri::RenderedUri;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{path::Path, sync::Arc};
    use urn_rs::UrnBuilder;
    use vec1::vec1;

    /// What the identifier of a `entity_type` entity named `{{ name }}` renders for a record whose
    /// `name` is `value`.
    fn identifier(entity_type: &str, value: &str) -> Option<RenderedUri> {
        let mut runner = TemplateRunner::new();
        let location = TemplateLocation::new(Arc::from(Path::new("m.json5")), TemplateSite::EntityName);
        let template = cleaned_identifier(&NameBuf::new(entity_type).unwrap(), vec1![TemplateSource::new("{{ name }}")]);
        let compiled = runner.compile_uri(&template, &location).unwrap();
        let record = json!({ "name": value });
        runner
            .resolver()
            .resolve_uri(&compiled, TemplateInput::new(&record, &RunVariables::none()))
            .unwrap()
    }

    #[test]
    fn the_type_segment_renders_as_the_urn_builder_builds_it() {
        for (entity_type, name) in [("WeatherObserved", "E7W"), ("ex:Device", "7"), ("Road_segment", "A-1")] {
            assert_eq!(
                identifier(entity_type, name),
                Some(RenderedUri::Urn(UrnBuilder::new("ngsi-ld", &format!("{entity_type}:{name}")).build().unwrap())),
                "{entity_type}"
            );
        }
    }

    #[test]
    fn a_type_name_outside_uri_text_is_refused_for_each_record_rather_than_when_it_loads() {
        let mut runner = TemplateRunner::new();
        let location = TemplateLocation::new(Arc::from(Path::new("m.json5")), TemplateSite::EntityName);
        let template = cleaned_identifier(&NameBuf::new("Žival").unwrap(), vec1![TemplateSource::new("{{ name }}")]);
        let compiled = runner.compile_uri(&template, &location).unwrap();
        let record = json!({ "name": "A" });

        assert!(
            runner
                .resolver()
                .resolve_uri(&compiled, TemplateInput::new(&record, &RunVariables::none()))
                .is_err()
        );
    }
}
