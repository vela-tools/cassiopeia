use crate::document::{qualifiers::QualifierDeclaration, template_form::TemplateForm};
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
    /// A value read as text and parsed as a URI, as a mapping format v4 `datasetId` sub-attribute is.
    ///
    /// Exists for mapping format v4 only, and is removed with it.
    V4(QualifierDeclaration<F>),
}
