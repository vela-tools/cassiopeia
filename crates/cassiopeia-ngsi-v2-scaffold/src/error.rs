use crate::scaffold_note::NotedMember;
use cassiopeia_mapping::{
    error::MappingError,
    template::{TemplateSource, uri::uri_template_error::UriTemplateError},
};
use cassiopeia_mapping_v5::print_error::PrintError;
use cassiopeia_ngsi_ld::entity::error::NgsiLdError;
use cassiopeia_ngsi_v2::entity::entity_type::EntityType;
use thiserror::Error;

/// Why no mapping could be written for an entity type.
///
/// Each is a fault of the rules, or of their caller, rather than of the data: the rules repair every
/// name and write every template so that the mapping reader loads it, and a mapping is printed and
/// read back before it is written, so a mapping that would not load is refused here and never
/// written.
#[derive(Debug, Error)]
pub enum ScaffoldError {
    /// The type is not among the types named for the rules.
    #[error("the entity type `{entity_type}` is not among the known types")]
    Unnamed {
        /// The entity type, as served.
        entity_type: EntityType,
    },
    /// The name the rules gave an attribute, or a metadata, is still no NGSI-LD name.
    #[error("the name of {member} of the entity type `{entity_type}` cannot be written as an NGSI-LD name")]
    Name {
        /// The entity type, as served.
        entity_type: EntityType,
        /// The attribute or metadata.
        member: NotedMember,
        /// Why the name is no name.
        source: NgsiLdError,
    },
    /// The type name the rules gave an entity type is still no NGSI-LD type name.
    #[error("the entity type `{entity_type}` cannot be written as an NGSI-LD type name")]
    TypeName {
        /// The entity type, as served.
        entity_type: EntityType,
        /// Why the type name is no type name.
        source: NgsiLdError,
    },
    /// A template the rules wrote can never render a URI.
    #[error("the template `{template}` written for the entity type `{entity_type}` can never render a URI")]
    UriTemplate {
        /// The entity type, as served.
        entity_type: EntityType,
        /// The template.
        template: TemplateSource,
        /// Why it renders none.
        source: UriTemplateError,
    },
    /// The mapping cannot be printed as mapping format v5.
    #[error("the mapping of the entity type `{entity_type}` cannot be printed as mapping format v5")]
    Print {
        /// The entity type, as served.
        entity_type: EntityType,
        /// Why it cannot be printed.
        source: PrintError,
    },
    /// The printed mapping does not load.
    #[error("the mapping printed for the entity type `{entity_type}` does not load")]
    Load {
        /// The entity type, as served.
        entity_type: EntityType,
        /// Why it does not load, boxed so this variant does not enlarge every `Result` carrying the
        /// error.
        source: Box<MappingError>,
    },
    /// The printed mapping loads as another mapping than the one printed.
    #[error("the mapping printed for the entity type `{entity_type}` loads as another mapping than the one printed")]
    ReadBackDiffers {
        /// The entity type, as served.
        entity_type: EntityType,
    },
}
