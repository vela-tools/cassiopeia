use crate::document::{item_source::ItemSource, qualifiers::QualifierDeclaration, template_form::TemplateForm};
use derive_where::derive_where;

/// What an attribute instance's `datasetId` is rendered from (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.5.1).
#[derive_where(Debug, Clone, PartialEq)]
pub enum DatasetIdDeclaration<F: TemplateForm> {
    /// A URI template. A record for which it renders nothing, or renders `@none`, gives the default
    /// instance.
    Uri(F::Uri),
    /// The literal `@none`, which names the default instance, written without a `datasetId`.
    DefaultInstance,
    /// One instance per item of a list, the declaration's `each`, each told apart by the
    /// `datasetId` its URI template renders with the item bound as `item` (clause 4.5.5). An item for
    /// which it renders nothing, or renders `@none`, gives the default instance.
    ///
    /// The `datasetId` is the only member that tells the instances of one declaration apart, so a
    /// declaration with `each` always declares one, and the template reads `item`.
    Each {
        /// What the items are read from, by the rule of an entity template's `each`.
        items: ItemSource<F>,
        /// The URI template each item's `datasetId` is rendered from.
        dataset_id: F::Uri,
    },
    /// A value read as text and parsed as a URI, as a mapping format v4 `datasetId` sub-attribute is.
    ///
    /// Exists for mapping format v4 only, and is removed with it.
    V4(QualifierDeclaration<F>),
}

impl<F: TemplateForm> DatasetIdDeclaration<F> {
    /// The URI template the `datasetId` is rendered from, for each record or for each item, or
    /// `None` when none is.
    #[must_use]
    pub const fn uri(&self) -> Option<&F::Uri> {
        match self {
            DatasetIdDeclaration::Uri(template) | DatasetIdDeclaration::Each { dataset_id: template, .. } => Some(template),
            DatasetIdDeclaration::DefaultInstance | DatasetIdDeclaration::V4(_) => None,
        }
    }

    /// What the declaration's items are read from, when it gives one instance per item.
    #[must_use]
    pub const fn items(&self) -> Option<&ItemSource<F>> {
        match self {
            DatasetIdDeclaration::Each { items, .. } => Some(items),
            DatasetIdDeclaration::Uri(_) | DatasetIdDeclaration::DefaultInstance | DatasetIdDeclaration::V4(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        compilation_fixture::uri_template,
        document::{dataset_id_declaration::DatasetIdDeclaration, item_source::ItemSource, template_form::Written},
        template::TemplateSource,
    };
    use pretty_assertions::assert_eq;

    #[test]
    fn a_template_and_an_each_render_a_uri_and_only_an_each_gives_items() {
        let rendered = DatasetIdDeclaration::<Written>::Uri(uri_template("urn:ngsi-ld:Dataset:{{ model }}"));
        let each = DatasetIdDeclaration::<Written>::Each {
            items: ItemSource::Template(TemplateSource::new("{{ types }}")),
            dataset_id: uri_template("urn:ngsi-ld:Dataset:{{ item.t }}"),
        };

        assert_eq!(rendered.uri(), Some(&uri_template("urn:ngsi-ld:Dataset:{{ model }}")));
        assert_eq!(rendered.items(), None);
        assert_eq!(each.uri(), Some(&uri_template("urn:ngsi-ld:Dataset:{{ item.t }}")));
        assert_eq!(each.items(), Some(&ItemSource::Template(TemplateSource::new("{{ types }}"))));
    }

    #[test]
    fn the_default_instance_renders_no_uri_and_gives_no_items() {
        let default = DatasetIdDeclaration::<Written>::DefaultInstance;

        assert_eq!(default.uri(), None);
        assert_eq!(default.items(), None);
    }
}
