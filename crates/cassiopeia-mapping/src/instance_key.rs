use crate::{
    document::{attribute_declaration::AttributeDeclaration, template_form::Compiled},
    template::{resolver::TemplateResolver, template_input::TemplateInput, uri::uri_failure::UriFailure},
};
use cassiopeia_ngsi_ld::entity::dataset_reference::DatasetReference;
use serde::{Deserialize, Serialize};

/// The attribute instance one record names for a declaration whose instances are told apart by the
/// `datasetId` each record renders.
///
/// ETSI GS CIM 009 v1.9.1 clause 4.5.5 tells the instances of an attribute apart by their
/// `datasetId`, so the records naming one key contribute one instance, and a current-state store
/// keeps the one observed last among them (clause 4.5.5.3). Keys are compared as the stage writing
/// the instance reads them, so two spellings of one dataset, such as a URN in two cases, name one
/// instance.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstanceKey {
    /// The instance the rendered `datasetId` names: the default instance when it renders nothing or
    /// `@none`.
    Instance(DatasetReference),
    /// No instance that can be written: the `datasetId` failed to render, or rendered text that is
    /// neither a URI nor `@none`. Such records are ranked together, so the one observed last among
    /// them is kept, and the loss of its instance is reported as a single record's would be.
    Unwritable,
}

impl InstanceKey {
    /// The instance the record read as `input` names for `declaration`, a top-level declaration
    /// keyed by the `datasetId` each record renders (see
    /// [`AttributeDeclaration::is_keyed_by_dataset_id`]), or `None` for a declaration that is not.
    /// The instance one item of a declaration with `each` gives is named by `input` binding the
    /// item.
    ///
    /// Every stage that tells a keyed declaration's instances apart reads the key here, so the
    /// stage ranking a record, the one minting the objects of a relationship that is the instance
    /// or the relationships nested beneath it, and the one reading them back all name the same
    /// instance for it.
    #[must_use]
    pub fn named_by(declaration: &AttributeDeclaration<Compiled>, resolver: &TemplateResolver, input: TemplateInput<'_>) -> Option<InstanceKey> {
        if !declaration.is_keyed_by_dataset_id() {
            return None;
        }
        InstanceKey::rendered(declaration, resolver, input)
    }

    /// The instance the item `input` binds names for `declaration`, a sub-attribute declaration
    /// with `each`, or `None` for a sub-attribute without one, whose instances are told apart by
    /// the declaration alone.
    #[must_use]
    pub fn named_beneath(declaration: &AttributeDeclaration<Compiled>, resolver: &TemplateResolver, input: TemplateInput<'_>) -> Option<InstanceKey> {
        declaration.each()?;
        InstanceKey::rendered(declaration, resolver, input)
    }

    /// The instance the `datasetId` of `declaration`, rendered for `input`, names, or `None` when
    /// it renders none.
    fn rendered(declaration: &AttributeDeclaration<Compiled>, resolver: &TemplateResolver, input: TemplateInput<'_>) -> Option<InstanceKey> {
        let template = declaration.qualifiers().dataset_id().as_ref()?.uri()?;
        Some(InstanceKey::of_rendered(resolver.resolve_uri_text(template, input)))
    }

    /// The dataset the key names, or `None` when it names no instance that can be written.
    #[must_use]
    pub const fn dataset(&self) -> Option<&DatasetReference> {
        match self {
            InstanceKey::Instance(dataset) => Some(dataset),
            InstanceKey::Unwritable => None,
        }
    }

    /// The instance a `datasetId` URI template that rendered `rendered` names.
    #[must_use]
    pub fn of_rendered(rendered: Result<Option<String>, UriFailure>) -> InstanceKey {
        match rendered {
            Ok(None) => InstanceKey::Instance(DatasetReference::Default),
            Ok(Some(text)) => InstanceKey::read(&text),
            // Text that is no URI may still be `@none`, which names the default instance.
            Err(UriFailure::Invalid(invalid)) => InstanceKey::read(invalid.text()),
            Err(UriFailure::Template(_) | UriFailure::NotText { .. } | UriFailure::SectionRefused { .. }) => InstanceKey::Unwritable,
        }
    }

    /// The instance the rendered text `text` names.
    fn read(text: &str) -> InstanceKey {
        DatasetReference::read(text).map_or(InstanceKey::Unwritable, InstanceKey::Instance)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        instance_key::InstanceKey,
        template::{TemplateSource, uri::uri_failure::UriFailure},
    };
    use cassiopeia_ngsi_ld::entity::{dataset_id::DatasetId, dataset_reference::DatasetReference, invalid_uri::InvalidUri, ngsi_ld_uri::NgsiLdUri};
    use cassiopeia_uri_template::non_text_shape::NonTextShape;
    use pretty_assertions::assert_eq;

    fn named(text: &str) -> InstanceKey {
        InstanceKey::Instance(DatasetReference::Named(DatasetId::new(text).unwrap()))
    }

    fn invalid(text: &str) -> InvalidUri {
        NgsiLdUri::parse(text.to_owned()).unwrap_err()
    }

    #[test]
    fn a_template_rendering_nothing_or_none_names_the_default_instance() {
        let default = InstanceKey::Instance(DatasetReference::Default);

        assert_eq!(InstanceKey::of_rendered(Ok(None)), default);
        assert_eq!(InstanceKey::of_rendered(Ok(Some("@none".to_owned()))), default);
        assert_eq!(InstanceKey::of_rendered(Err(UriFailure::Invalid(invalid("@none")))), default);
    }

    #[test]
    fn a_rendered_uri_names_its_dataset_however_its_scheme_is_cased() {
        assert_eq!(
            InstanceKey::of_rendered(Ok(Some("URN:NGSI-LD:Dataset:gfs".to_owned()))),
            named("urn:ngsi-ld:Dataset:gfs")
        );
    }

    #[test]
    fn text_that_names_no_dataset_and_a_template_that_gives_no_text_name_no_writable_instance() {
        assert_eq!(InstanceKey::of_rendered(Ok(Some("gfs model".to_owned()))), InstanceKey::Unwritable);
        assert_eq!(
            InstanceKey::of_rendered(Err(UriFailure::Invalid(invalid("gfs model")))),
            InstanceKey::Unwritable
        );
        assert_eq!(
            InstanceKey::of_rendered(Err(UriFailure::NotText {
                template: TemplateSource::new("{{ model }}"),
                shape: NonTextShape::Object,
            })),
            InstanceKey::Unwritable
        );
    }

    #[test]
    fn a_key_round_trips_through_its_wire_form() {
        for key in [
            InstanceKey::Instance(DatasetReference::Default),
            named("urn:ngsi-ld:Dataset:a"),
            InstanceKey::Unwritable,
        ] {
            let encoded = serde_json::to_string(&key).unwrap();

            assert_eq!(serde_json::from_str::<InstanceKey>(&encoded).unwrap(), key);
        }
    }
}
