use cassiopeia_mapping::{
    document::entity_label::EntityLabel,
    error::MappingError,
    refusal::declaration_path::DeclarationPath,
    template::uri::uri_template_error::UriTemplateError,
};
use cassiopeia_mapping_v5::print_error::PrintError;
use derive_more::Display;
use thiserror::Error;

/// Where the document a migrated mapping's text reads back as first differs from the migrated
/// document.
#[derive(Debug, Clone, PartialEq, Eq, Display)]
pub enum ReadBackDifference {
    /// The entity template of this label differs.
    #[display("the entity template `{_0}`")]
    Entity(EntityLabel),
    /// The two documents declare different entity templates, or the text prints differently.
    #[display("its entity templates")]
    Document,
}

/// Why a v4 mapping cannot be migrated to mapping format v5.
///
/// Every variant but [`Mapping`](MigrationError::Mapping) is a defect of the migration, which
/// converts every mapping v4 loads into a document v5 text writes.
#[derive(Debug, Error)]
pub enum MigrationError {
    /// The v4 mapping cannot be read, so it runs nothing to migrate.
    #[error(transparent)]
    Mapping(#[from] MappingError),

    /// An identifier the migration writes is no URI template.
    #[error("The identifier the migration writes at {declaration} is no URI template")]
    UnclassifiableIdentifier {
        /// Where the identifier is.
        declaration: DeclarationPath,
        /// Why its text is no URI template.
        #[source]
        source: UriTemplateError,
    },

    /// The migrated document holds a value no v5 text writes.
    #[error("The migrated document cannot be printed as mapping format v5")]
    Unprintable(#[from] PrintError),

    /// The v5 text printed from the migrated document is refused when it is read.
    #[error("The mapping format v5 text the migration prints cannot be read back")]
    ReadBackRefused {
        /// Why the text is refused.
        #[source]
        source: MappingError,
    },

    /// The v5 text printed from the migrated document reads back as another document.
    #[error("The mapping format v5 text the migration prints reads back differently, first at {difference}")]
    ReadBack {
        /// Where the two documents first differ.
        difference: ReadBackDifference,
    },
}
