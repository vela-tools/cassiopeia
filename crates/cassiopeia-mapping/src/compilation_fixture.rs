//! What the tests of compiling a mapping document share: the names, templates and documents they
//! are built from, and how a document is compiled.

use crate::{
    conversion::{property_conversion::PropertyConversion, value_reading::ValueReading},
    document::{
        attribute_declaration::AttributeDeclaration,
        attribute_instances::AttributeInstances,
        entity_label::EntityLabel,
        structured_value::StructuredValue,
        template_form::Written,
        value_declaration::ValueDeclaration,
    },
    source_reads::{SourceKey, SourceReads},
    template::{
        CompiledTemplate,
        TemplateSource,
        runner::TemplateRunner,
        template_namespaces::TemplateNamespaces,
        uri::{
            compiled_uri_template::CompiledUriTemplate,
            uri_template::{UriForm, UriTemplate},
        },
    },
    template_location::TemplateLocation,
    template_site::TemplateSite,
};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use std::{collections::BTreeSet, path::Path, sync::Arc};

/// A template that cannot be compiled.
pub(crate) const BROKEN: &str = "{{ a | upper ";

/// The namespaces every template of these tests is compiled under.
pub(crate) const NAMESPACES: TemplateNamespaces = TemplateNamespaces::Entities;

/// The URI template `template` compiled at `site`.
pub(crate) fn compiled_uri(template: &str, site: TemplateSite) -> CompiledUriTemplate {
    TemplateRunner::new().compile_uri(&uri_template(template), &location(site)).unwrap()
}

/// The value one template `template` reads.
pub(crate) fn written(template: &str) -> ValueDeclaration<Written> {
    ValueDeclaration::Structured(StructuredValue::Template(source(template)))
}

/// Where a template at `site` of the test document stands.
pub(crate) fn location(site: TemplateSite) -> TemplateLocation {
    TemplateLocation::new(document(), site)
}

/// Where a template at `site` of the entity template `sensor` of the test document stands, as a
/// document whose templates read the entity namespaces names it.
pub(crate) fn entity_location(site: TemplateSite) -> TemplateLocation {
    TemplateLocation::in_entity(document(), Arc::new(label("sensor")), site)
}

/// The template `template` compiled at `site` of the entity template `sensor`.
pub(crate) fn entity_compiled(template: &str, site: TemplateSite) -> CompiledTemplate {
    TemplateRunner::new().compile(&source(template), &entity_location(site), NAMESPACES).unwrap()
}

/// The URI template `template` compiled at `site` of the entity template `sensor`.
pub(crate) fn entity_compiled_uri(template: &str, site: TemplateSite) -> CompiledUriTemplate {
    TemplateRunner::new().compile_uri(&uri_template(template), &entity_location(site)).unwrap()
}

/// The reading of a value as text.
pub(crate) fn text() -> PropertyConversion {
    PropertyConversion::One(ValueReading::Text)
}

/// The test document.
pub(crate) fn document() -> Arc<Path> {
    Arc::from(Path::new("sensor.json5"))
}

/// The template source `text`.
pub(crate) fn source(text: &str) -> TemplateSource {
    TemplateSource::new(text)
}

/// The name `text`.
pub(crate) fn name(text: &str) -> NameBuf {
    NameBuf::new(text).unwrap()
}

/// One declaration, holding no instances.
pub(crate) fn single(declaration: AttributeDeclaration<Written>) -> AttributeInstances<Written> {
    AttributeInstances::Single(Box::new(declaration))
}

/// A URI template that cannot be compiled.
pub(crate) fn broken_uri() -> UriTemplate {
    UriTemplate::new(UriForm::Whole(source(BROKEN)), NAMESPACES)
}

/// The reads of the record keys `names`.
pub(crate) fn keys(names: &[&str]) -> SourceReads {
    SourceReads::Keys(names.iter().map(|key| SourceKey::new(key)).collect::<BTreeSet<SourceKey>>())
}

/// The template `template` compiled at `site`.
pub(crate) fn compiled(template: &str, site: TemplateSite) -> CompiledTemplate {
    TemplateRunner::new().compile(&source(template), &location(site), NAMESPACES).unwrap()
}

/// The URI template `template` classifies to.
pub(crate) fn uri_template(template: &str) -> UriTemplate {
    UriTemplate::classify(&source(template), NAMESPACES).unwrap()
}

/// The entity label `text`.
pub(crate) fn label(text: &str) -> EntityLabel {
    EntityLabel::new(text).unwrap()
}
