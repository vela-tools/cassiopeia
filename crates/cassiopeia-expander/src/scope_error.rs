use cassiopeia_mapping::template::{error::TemplateError, field_reference::FieldReference, template_origin::TemplateOrigin};
use cassiopeia_ngsi_ld::entity::error::NgsiLdError;
use cassiopeia_uri_template::non_text_shape::NonTextShape;
use thiserror::Error;

/// Failures raised while generating the scope of an expanded entity.
///
/// Every failure names the scope template it met, as the mapping document wrote it and where it is
/// declared, so the failures of two entity templates of one mapping format v5 document are told
/// apart. The origin is boxed so these variants do not enlarge every `Result` carrying the failure
/// past the large-error threshold.
#[derive(Debug, Error)]
pub enum ScopeError {
    /// A scope template failed to resolve against the source record. The template's own error names
    /// its declaration and mapping document, so it is the whole message.
    #[error(transparent)]
    Template(#[from] TemplateError),

    /// A resolved scope value cannot be the scope of the entity being written.
    #[error("The resolved scope '{rejected}' cannot be the entity's scope")]
    Invalid {
        /// The scope template the value was resolved from, as the mapping document wrote it and
        /// where it is declared.
        origin: Box<TemplateOrigin>,
        /// The rejected scope text, kept as-is because it is unvalidated input.
        rejected: Box<str>,
        /// Why the scope was rejected.
        #[source]
        source: NgsiLdError,
    },

    /// A scope template reads a field whose value, after the filters its plain reference applies, is
    /// not text where a scope needs text: a reference read as the whole scope gives a boolean, a
    /// number or an object, or a reference printed into a longer scope gives a boolean, an array or
    /// an object. Its JSON rendering, such as `true`, would be written as a scope the source never
    /// meant.
    #[error("The scope template `{template}` reads `{field}`, which holds {shape}, not a scope", template = .origin.source)]
    FieldNotText {
        /// The scope template exactly as the mapping document wrote it, and where it is declared.
        origin: Box<TemplateOrigin>,
        /// The plain reference the template reads, filters included.
        field: FieldReference,
        /// What the reference gives instead of text.
        shape: NonTextShape,
    },

    /// A scope template's expression resolves to a value that is not text, so its JSON rendering
    /// would be written as a scope the source never meant.
    #[error("The scope template `{template}` resolves to {shape}, not a scope", template = .origin.source)]
    ValueNotText {
        /// The scope template exactly as the mapping document wrote it, and where it is declared.
        origin: Box<TemplateOrigin>,
        /// What the expression resolves to instead of text.
        shape: NonTextShape,
    },

    /// A scope template resolves to a list of scopes, one of whose items is not text, so it names no
    /// scope of its own.
    #[error("The scope template `{template}` gives a list whose item {position} holds {shape}, not a scope", template = .origin.source)]
    ItemNotText {
        /// The scope template exactly as the mapping document wrote it, and where it is declared.
        origin: Box<TemplateOrigin>,
        /// Where the item sits in the list, counted from 1.
        position: usize,
        /// What the item holds instead of text.
        shape: NonTextShape,
    },
}
