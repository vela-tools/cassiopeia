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
}
