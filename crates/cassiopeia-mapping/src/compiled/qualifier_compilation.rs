use crate::{
    compiled::declaration_compilation::DeclarationCompiler,
    declaration_trail::{DeclarationTrail, Nesting},
    document::{
        dataset_id_declaration::DatasetIdDeclaration,
        qualifiers::{QualifierDeclaration, Qualifiers},
        template_form::{Compiled, Written},
    },
    error::Result,
    template_site::TemplateSite,
};
use cassiopeia_ngsi_ld::entity::{attribute_qualifier::AttributeQualifier, name::NameBuf};

/// The qualifiers of a declaration, compiled: its `datasetId`, `observedAt` and `expiresAt`, each
/// reported at the sub-attribute named after it.
impl DeclarationCompiler<'_> {
    /// Compiles the `datasetId`, `observedAt` and `expiresAt` of the declaration `name`.
    pub(crate) fn qualifiers(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        qualifiers: &Qualifiers<Written>,
    ) -> Result<Qualifiers<Compiled>> {
        Ok(Qualifiers::new(
            self.dataset_id(owners, name, qualifiers.dataset_id().as_ref())?,
            self.qualifier(owners, name, AttributeQualifier::ObservedAt, qualifiers.observed_at().as_ref())?,
            self.qualifier(owners, name, AttributeQualifier::ExpiresAt, qualifiers.expires_at().as_ref())?,
        ))
    }

    /// Compiles the `datasetId` of the declaration `name`, declared as a sub-attribute named after
    /// it.
    fn dataset_id(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        declared: Option<&DatasetIdDeclaration<Written>>,
    ) -> Result<Option<DatasetIdDeclaration<Compiled>>> {
        let Some(declared) = declared else {
            return Ok(None);
        };
        let frame = DeclarationTrail::below(name, Nesting::SubAttribute, owners);
        let site = || TemplateSite::Attribute(DeclarationTrail::path_of(Some(&frame), &NameBuf::from(AttributeQualifier::DatasetId)));
        Ok(Some(match declared {
            DatasetIdDeclaration::Uri(template) => DatasetIdDeclaration::Uri(self.uri(template, site())?),
            DatasetIdDeclaration::Each { items, dataset_id } => {
                let each_site = TemplateSite::AttributeEach(Box::new(DeclarationTrail::path_of(owners, name)));
                DatasetIdDeclaration::Each {
                    items: self.outer_items(|compiler| compiler.item_source(items, &each_site))?,
                    dataset_id: self.uri(dataset_id, site())?,
                }
            }
            DatasetIdDeclaration::DefaultInstance => DatasetIdDeclaration::DefaultInstance,
            DatasetIdDeclaration::V4(qualifier) => match self.qualifier(owners, name, AttributeQualifier::DatasetId, Some(qualifier))? {
                Some(compiled) => DatasetIdDeclaration::V4(compiled),
                None => return Ok(None),
            },
        }))
    }

    /// Compiles one qualifier of the declaration `name`, declared as a sub-attribute named after the
    /// qualifier.
    pub(crate) fn qualifier(
        &mut self,
        owners: Option<&DeclarationTrail<'_>>,
        name: &NameBuf,
        qualifier: AttributeQualifier,
        declared: Option<&QualifierDeclaration<Written>>,
    ) -> Result<Option<QualifierDeclaration<Compiled>>> {
        let Some(declared) = declared else {
            return Ok(None);
        };
        let frame = DeclarationTrail::below(name, Nesting::SubAttribute, owners);
        let value = self.value(Some(&frame), &NameBuf::from(qualifier), declared.value())?;
        Ok(Some(QualifierDeclaration::new(value, declared.reading())))
    }
}
