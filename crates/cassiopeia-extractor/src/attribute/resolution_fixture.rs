//! An attribute of a mapping format v4 or v5 document compiled and resolved against one record,
//! which the tests of attribute resolution share.

use crate::{
    attribute::{
        declared_value::DeclaredValue,
        resolution_context::ResolutionContext,
        resolution_error::ResolutionError,
        value_resolution::{convert_declared, read_declared},
    },
    dropped_attributes::DroppedAttributes,
};
use cassiopeia_batch_sink::batch_sink::BatchSink;
use cassiopeia_ir::{attribute_content::AttributeContent, entity_relationships::EntityRelationships};
use cassiopeia_mapping::{
    compiled::{compiled_entity_template::CompiledEntityTemplate, compiled_mapping::CompiledMapping},
    document::{attribute_declaration::AttributeDeclaration, template_form::Compiled, value_declaration::ValueDeclaration},
    template::{input_reading::InputReading, resolver::TemplateResolver, runner::TemplateRunner, template_input::TemplateInput},
};
use cassiopeia_mapping_v4::read as v4;
use cassiopeia_mapping_v5::read as v5;
use cassiopeia_ngsi_ld::entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri};
use cassiopeia_time_zone::iana_time_zone::IanaTimeZone;
use cassiopeia_unreadable_timestamps::timestamp_loss::TimestampLoss;
use serde_json::{Map, Value as JsonValue};
use std::{path::Path, sync::Arc};

/// The attribute or sub-attribute name `value`.
pub(crate) fn name(value: &str) -> NameBuf {
    NameBuf::new(value).unwrap()
}

/// The value, as JSON, of the format v5 `Property` declared as `{ value: "<template>" }` over
/// `record`, or `None` when it holds none, checked to have dropped no null and refused no value.
pub(crate) fn v5_property_value(template: &str, record: JsonValue) -> Option<JsonValue> {
    v5_property(template, record).unwrap()
}

/// Why the format v5 `Property` declared as `{ value: "<template>" }` could not be read from
/// `record`, checked to have failed.
pub(crate) fn v5_property_failure(template: &str, record: JsonValue) -> ResolutionError {
    v5_property(template, record).unwrap_err()
}

/// The value, as JSON, of the format v5 `Property` declared as `{ value: "<template>" }` over
/// `record`, or why it could not be read, checked to have dropped no null and refused no value.
fn v5_property(template: &str, record: JsonValue) -> Result<Option<JsonValue>, ResolutionError> {
    let resolution = Resolution::v5(&format!(r#"{{ value: "{template}" }}"#), record);
    let read = read_declared(&resolution.context(), &name("value"), resolution.declared())?;
    let content = convert_declared::<AttributeContent>(&resolution.context(), &name("value"), read);

    assert!(resolution.dropped.nulls.is_empty(), "{template}");
    assert!(resolution.dropped.unusable_values.is_empty(), "{template}");
    Ok(content.map(|content| match content {
        AttributeContent::Value(value) => serde_json::to_value(value).unwrap(),
        other @ (AttributeContent::Json(_) | AttributeContent::Vocab(_) | AttributeContent::Language(_)) => {
            panic!("expected the value of a Property, got {other:?}")
        }
    }))
}

/// One attribute named `value`, compiled, with the record it is read from and the sinks its losses
/// are recorded in.
pub(crate) struct Resolution {
    resolver: TemplateResolver,
    template: Arc<CompiledEntityTemplate>,
    record: JsonValue,
    reading: InputReading,
    relationships: EntityRelationships,
    entity: NgsiLdUri,
    pub(crate) dropped: DroppedAttributes,
}

impl Resolution {
    /// The attribute `value`, declared as `attribute` in a mapping format v4 document, read
    /// from `record` without run variables.
    pub(crate) fn new(attribute: &str, record: JsonValue) -> Resolution {
        let document = format!(r#"{{ version: "v4", dataModel: "Thing", identity: {{ entityName: "thing" }}, attributes: {{ value: {attribute} }} }}"#);
        let mut runner = TemplateRunner::new();
        let (mapping, _) = v4::compile(&document, Path::new("resolution.json5"), &mut runner).unwrap();
        Resolution::of(&runner, &mapping, record)
    }

    /// The attribute `value`, declared as `attribute` in a mapping format v5 document, read from
    /// `record` without run variables.
    pub(crate) fn v5(attribute: &str, record: JsonValue) -> Resolution {
        let document = format!(r#"{{ version: "v5", entities: {{ thing: {{ id: "urn:ngsi-ld:Thing:thing", type: "Thing", value: {attribute} }} }} }}"#);
        let mut runner = TemplateRunner::new();
        let (mapping, _) = v5::compile(&document, Path::new("resolution.json5"), &mut runner).unwrap();
        Resolution::of(&runner, &mapping, record)
    }

    /// The last entity template of `mapping`, compiled by `runner`, read from `record`.
    fn of(runner: &TemplateRunner, mapping: &CompiledMapping, record: JsonValue) -> Resolution {
        Resolution {
            resolver: runner.resolver(),
            template: Arc::clone(mapping.entities().last().unwrap()),
            record,
            reading: InputReading::none(),
            relationships: EntityRelationships::default(),
            entity: "urn:ngsi-ld:Thing:thing".parse().unwrap(),
            dropped: DroppedAttributes::new(),
        }
    }

    /// The same resolution, read with the run variables `variables`, a JSON object.
    pub(crate) fn with_variables(self, variables: JsonValue) -> Resolution {
        let JsonValue::Object(variables) = variables else {
            panic!("run variables are a JSON object");
        };

        Resolution {
            reading: InputReading::new(variables, None),
            ..self
        }
    }

    /// The same resolution, read from an input stating that it writes a time without a zone in the
    /// IANA zone `zone`.
    pub(crate) fn in_zone(self, zone: &str) -> Resolution {
        Resolution {
            reading: InputReading::new(Map::new(), Some(IanaTimeZone::named(zone).unwrap())),
            ..self
        }
    }

    /// The declaration of the attribute, or of its first instance.
    pub(crate) fn declaration(&self) -> &AttributeDeclaration<Compiled> {
        self.template.attributes()[0].first()
    }

    /// The declarations of every instance of the attribute.
    pub(crate) fn declarations(&self) -> &[AttributeDeclaration<Compiled>] {
        self.template.attributes()[0].declarations()
    }

    /// The value the attribute declares, which is read whole.
    pub(crate) fn declared(&self) -> DeclaredValue<'_> {
        DeclaredValue::of_declaration(self.declaration()).unwrap()
    }

    /// What the attribute's value is read from.
    pub(crate) fn value(&self) -> &ValueDeclaration<Compiled> {
        match self.declared() {
            DeclaredValue::Read { value, .. } => value,
            other @ (DeclaredValue::LanguageMap(..) | DeclaredValue::Vocab { .. }) => panic!("expected a value read whole, got {other:?}"),
        }
    }

    /// The top-level context the attribute resolves in.
    pub(crate) fn context(&self) -> ResolutionContext<'_> {
        ResolutionContext::new(
            TemplateInput::new(&self.record, &self.reading),
            &self.resolver,
            &self.relationships,
            &self.dropped,
            &self.entity,
            None,
            None,
        )
    }

    /// Every timestamp loss recorded, as its kind, the attribute it is filed under, its example
    /// text and how many records carried it.
    pub(crate) fn timestamp_losses(self) -> Vec<(TimestampLoss, String, String, u64)> {
        BatchSink::from(self.dropped.timestamps)
            .into_entries()
            .map(|(key, lost)| (key.loss, key.attribute.to_string(), lost.example.to_string(), lost.occurrences.get()))
            .collect()
    }
}
