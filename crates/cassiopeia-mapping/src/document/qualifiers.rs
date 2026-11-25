use crate::{
    conversion::property_conversion::PropertyConversion,
    document::{dataset_id_declaration::DatasetIdDeclaration, template_form::TemplateForm, value_declaration::ValueDeclaration},
};
use derive_where::derive_where;
use getset::{CopyGetters, Getters};

/// One qualifier of an attribute: what its value is read from, and how it is read.
#[derive_where(Debug, Clone, PartialEq)]
#[derive(CopyGetters, Getters)]
pub struct QualifierDeclaration<F: TemplateForm> {
    /// What the qualifier's value is read from.
    #[getset(get = "pub")]
    value: ValueDeclaration<F>,
    /// How the value is read, as text unless a v4 `transformation` on the qualifier says otherwise.
    ///
    /// A reading other than text exists for mapping format v4 only, and is removed with it.
    #[getset(get_copy = "pub")]
    reading: PropertyConversion,
}

impl<F: TemplateForm> QualifierDeclaration<F> {
    /// The qualifier read from `value` as `reading` reads it.
    #[must_use]
    pub const fn new(value: ValueDeclaration<F>, reading: PropertyConversion) -> QualifierDeclaration<F> {
        QualifierDeclaration { value, reading }
    }
}

/// The qualifiers every attribute type takes besides its value member (ETSI GS CIM 009 v1.9.1
/// clauses 4.5.2.2, 4.5.5 and 4.22): `datasetId`, `observedAt` and `expiresAt`. A `Property`'s
/// `unitCode` is a member of the `Property` alone.
#[derive_where(Debug, Clone, PartialEq, Default)]
#[derive(Getters)]
#[getset(get = "pub")]
pub struct Qualifiers<F: TemplateForm> {
    /// The `datasetId`, which tells the instances of a multi-attribute apart (clause 4.5.5).
    dataset_id: Option<DatasetIdDeclaration<F>>,
    /// The `observedAt`, the instant the value was observed at.
    observed_at: Option<QualifierDeclaration<F>>,
    /// The `expiresAt`, the instant after which the value ceases to hold (clause 4.22).
    expires_at: Option<QualifierDeclaration<F>>,
}

impl<F: TemplateForm> Qualifiers<F> {
    /// The qualifiers `dataset_id`, `observed_at` and `expires_at`, each when declared.
    #[must_use]
    pub const fn new(
        dataset_id: Option<DatasetIdDeclaration<F>>,
        observed_at: Option<QualifierDeclaration<F>>,
        expires_at: Option<QualifierDeclaration<F>>,
    ) -> Qualifiers<F> {
        Qualifiers {
            dataset_id,
            observed_at,
            expires_at,
        }
    }
}
