//! What the tests of the filters Cassiopeia applies itself share: one template resolved as a value of
//! a mapping format v5 attribute over one record, and the causes its failure chains.

use crate::{
    template::{
        TemplateSource,
        error::TemplateError,
        input_reading::InputReading,
        runner::TemplateRunner,
        template_input::TemplateInput,
        template_namespaces::TemplateNamespaces,
    },
    template_location::TemplateLocation,
    template_site::TemplateSite,
};
use cassiopeia_ngsi_ld::{
    entity::{attribute_path::AttributePath, name::NameBuf},
    value::omitted_nulls::OmittedNulls,
};
use serde_json::Value as JsonValue;
use std::{error::Error, path::Path, sync::Arc};

/// What `source`, a value of the attribute `name` of a mapping format v5 entity, resolves to over
/// `record`.
pub(crate) fn resolved(source: &str, record: &JsonValue) -> Result<JsonValue, TemplateError> {
    let mut runner = TemplateRunner::new();
    let location = TemplateLocation::new(
        Arc::from(Path::new("station.json5")),
        TemplateSite::Attribute(AttributePath::top_level(NameBuf::new("name").unwrap())),
    );
    let compiled = runner.compile(&TemplateSource::new(source), &location, TemplateNamespaces::Entities).unwrap();
    let variables = InputReading::none();

    runner
        .resolver()
        .resolve(&compiled, TemplateInput::new(record, &variables), &mut OmittedNulls::default())
}

/// The causes `error` chains, from its hint on.
pub(crate) fn causes(error: &TemplateError) -> Vec<String> {
    let mut causes = Vec::new();
    let mut cause = error.source();
    while let Some(current) = cause {
        causes.push(current.to_string());
        cause = current.source();
    }
    causes
}
