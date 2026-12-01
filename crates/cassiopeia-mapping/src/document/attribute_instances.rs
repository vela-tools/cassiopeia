use crate::document::{attribute_declaration::AttributeDeclaration, template_form::TemplateForm};
use derive_where::derive_where;
use std::slice;
use vec1::Vec1;

/// One attribute declaration, or the instances of a multi-attribute (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.5).
#[derive_where(Debug, Clone, PartialEq)]
pub enum AttributeInstances<F: TemplateForm> {
    /// A single declaration, boxed so the enum is no larger than a list of instances.
    Single(Box<AttributeDeclaration<F>>),
    /// Several declarations of one attribute, told apart by `datasetId`, in declaration order.
    Multiple(Vec1<AttributeDeclaration<F>>),
}

impl<F: TemplateForm> AttributeInstances<F> {
    /// Every declaration, in order: the one, or each instance.
    #[must_use]
    pub fn declarations(&self) -> &[AttributeDeclaration<F>] {
        match self {
            AttributeInstances::Single(declaration) => slice::from_ref(declaration.as_ref()),
            AttributeInstances::Multiple(instances) => instances.as_slice(),
        }
    }

    /// The first declaration, which every instance shares its type with.
    #[must_use]
    pub fn first(&self) -> &AttributeDeclaration<F> {
        match self {
            AttributeInstances::Single(declaration) => declaration,
            AttributeInstances::Multiple(instances) => instances.first(),
        }
    }

    /// Whether any declaration gives instances told apart by the `datasetId` each record renders
    /// (see [`AttributeDeclaration::is_keyed_by_dataset_id`]), so the attribute holds one instance
    /// per dataset its records name rather than one per declaration.
    #[must_use]
    pub fn is_keyed_by_dataset_id(&self) -> bool {
        self.declarations().iter().any(AttributeDeclaration::is_keyed_by_dataset_id)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        compilation_fixture::uri_template,
        conversion::{property_conversion::PropertyConversion, value_reading::ValueReading},
        document::{
            attribute_declaration::AttributeDeclaration,
            attribute_instances::AttributeInstances,
            dataset_id_declaration::DatasetIdDeclaration,
            qualifiers::{QualifierDeclaration, Qualifiers},
            relationship_declaration::RelationshipDeclaration,
            relationship_objects::RelationshipObjects,
            structured_value::StructuredValue,
            template_form::Written,
            value_declaration::ValueDeclaration,
        },
        template::{
            TemplateSource,
            template_namespaces::TemplateNamespaces,
            uri::uri_template::{UriForm, UriTemplate},
        },
    };
    use vec1::vec1;

    fn relationship(dataset: &str) -> AttributeDeclaration<Written> {
        let observed_at = QualifierDeclaration::new(
            ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new("{{ time }}"))),
            PropertyConversion::One(ValueReading::Text),
        );
        let object = UriTemplate::new(UriForm::Whole(TemplateSource::new("{{ owner }}")), TemplateNamespaces::Entities);
        AttributeDeclaration::Relationship(
            RelationshipDeclaration::builder()
                .object(RelationshipObjects::One(object))
                .qualifiers(Qualifiers::new(Some(DatasetIdDeclaration::Uri(uri_template(dataset))), Some(observed_at), None))
                .build(),
        )
    }

    #[test]
    fn a_single_declaration_is_keyed_when_its_dataset_id_is_a_template() {
        assert!(AttributeInstances::Single(Box::new(relationship("urn:ngsi-ld:Dataset:{{ model }}"))).is_keyed_by_dataset_id());
        assert!(!AttributeInstances::Single(Box::new(relationship("urn:ngsi-ld:Dataset:gfs"))).is_keyed_by_dataset_id());
    }

    #[test]
    fn instances_are_keyed_when_any_declaration_is() {
        let keyed = AttributeInstances::Multiple(vec1![relationship("urn:ngsi-ld:Dataset:gfs"), relationship("urn:ngsi-ld:Dataset:{{ model }}")]);
        let literal = AttributeInstances::Multiple(vec1![relationship("urn:ngsi-ld:Dataset:gfs"), relationship("urn:ngsi-ld:Dataset:ecmwf")]);

        assert!(keyed.is_keyed_by_dataset_id());
        assert!(!literal.is_keyed_by_dataset_id());
    }
}
