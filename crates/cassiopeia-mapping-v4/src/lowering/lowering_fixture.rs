//! What the tests of the lowering share: how a bare v4 attribute is read, how a finding is
//! described, and the value one template reads.

use crate::{
    attribute::Attribute,
    ignored_key::{IgnoredKey, IgnoredKeyKind, IneffectiveKey},
};
use cassiopeia_mapping::{
    document::{structured_value::StructuredValue, template_form::Written, value_declaration::ValueDeclaration},
    template::TemplateSource,
};

/// The attribute `source` declares, as v4 reads it before the checks loading a document runs.
pub(crate) fn attribute(source: &str) -> Attribute {
    serde_json5::from_str(source).unwrap()
}

/// Where each of `findings` was found, and what it dropped.
pub(crate) fn described(findings: &[IgnoredKey]) -> Vec<(String, IgnoredKeyKind)> {
    findings.iter().map(|finding| (finding.site().to_string(), finding.kind().clone())).collect()
}

/// A finding at `site` that `key` is held without effect.
pub(crate) fn without_effect(site: &str, key: IneffectiveKey) -> (String, IgnoredKeyKind) {
    (site.to_owned(), IgnoredKeyKind::WithoutEffect(key))
}

/// The value one template `text` reads.
pub(crate) fn template(text: &str) -> ValueDeclaration<Written> {
    ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new(text)))
}
