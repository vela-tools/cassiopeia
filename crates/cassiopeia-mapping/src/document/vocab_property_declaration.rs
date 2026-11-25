use crate::{
    conversion::value_reading::IdentifierReading,
    document::{
        attribute_declaration::SubAttributes,
        qualifiers::Qualifiers,
        template_form::TemplateForm,
        value_declaration::ValueDeclaration,
        vocab_template::VocabTemplate,
    },
};
use cassiopeia_ngsi_ld::entity::value_type::ValueType;
use derive_where::derive_where;
use getset::Getters;
use typed_builder::TypedBuilder;
use vec1::Vec1;

/// A `VocabProperty`'s `vocab` member and how its values are read (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.20.2).
#[derive_where(Debug, Clone, PartialEq)]
pub enum VocabPropertyValue<F: TemplateForm> {
    /// One or more vocabulary values, each a literal or a URI template whose rendered text is read
    /// as a term, a compact IRI or an absolute IRI, or, under `reading`, as the identifier it names.
    Terms {
        /// The values, in order.
        terms: Vec1<VocabTemplate<F>>,
        /// The identifier each value is read as, when one is declared.
        reading: Option<IdentifierReading>,
    },
    /// One value read from the record as the identifier `reading` names.
    ///
    /// Exists for mapping format v4 only, whose `vocab` is read from a `source`, and is removed with
    /// it.
    V4 {
        /// What the `vocab` is read from.
        value: ValueDeclaration<F>,
        /// The identifier it is read as.
        reading: IdentifierReading,
    },
}

/// A `VocabProperty` (ETSI GS CIM 009 v1.9.1 Table 5.2.35-1).
#[derive_where(Debug, Clone, PartialEq)]
#[derive(Getters, TypedBuilder)]
#[getset(get = "pub")]
pub struct VocabPropertyDeclaration<F: TemplateForm> {
    /// The `vocab` and how its values are read.
    value: VocabPropertyValue<F>,
    /// The datatype of the value, written as its `valueType` member exactly as declared.
    #[builder(default)]
    value_type: Option<ValueType>,
    /// The `datasetId`, `observedAt` and `expiresAt` of the value.
    #[builder(default)]
    qualifiers: Qualifiers<F>,
    /// The sub-attributes, each an attribute of its own.
    #[builder(default)]
    sub_attributes: SubAttributes<F>,
}
