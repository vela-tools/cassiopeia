use crate::document::template_form::TemplateForm;
use derive_where::derive_where;
use std::slice;
use vec1::Vec1;

/// What a `Relationship`'s `object` is rendered from (ETSI GS CIM 009 v1.9.1 Table 5.2.6-1).
#[derive_where(Debug, Clone, PartialEq)]
pub enum RelationshipObjects<F: TemplateForm> {
    /// One URI template. Of the objects the entity's records give, the first is written, so one
    /// record, the first, decides the object.
    One(F::Uri),
    /// Several URI templates, each giving one object. Every distinct object the entity's records
    /// give is written, in the order it was first read, as several records join a
    /// `ListRelationship`'s objects.
    List(Vec1<F::Uri>),
}

impl<F: TemplateForm> RelationshipObjects<F> {
    /// The templates, in declaration order.
    #[must_use]
    pub fn templates(&self) -> &[F::Uri] {
        match self {
            RelationshipObjects::One(template) => slice::from_ref(template),
            RelationshipObjects::List(templates) => templates.as_slice(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        document::{relationship_objects::RelationshipObjects, template_form::Written},
        template::{
            template_namespaces::TemplateNamespaces,
            uri::uri_template::{UriForm, UriTemplate},
        },
    };
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
    use pretty_assertions::assert_eq;
    use vec1::vec1;

    fn literal(text: &str) -> UriTemplate {
        UriTemplate::new(UriForm::Literal(text.parse::<NgsiLdUri>().unwrap()), TemplateNamespaces::Entities)
    }

    #[test]
    fn one_object_is_one_template_and_a_list_is_each_of_its_templates_in_order() {
        let one = RelationshipObjects::<Written>::One(literal("urn:ngsi-ld:A:1"));
        let list = RelationshipObjects::<Written>::List(vec1![literal("urn:ngsi-ld:A:1"), literal("urn:ngsi-ld:A:2")]);

        assert_eq!(one.templates(), [literal("urn:ngsi-ld:A:1")]);
        assert_eq!(list.templates(), [literal("urn:ngsi-ld:A:1"), literal("urn:ngsi-ld:A:2")]);
    }
}
