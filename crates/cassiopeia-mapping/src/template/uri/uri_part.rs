use crate::template::{
    TemplateSource,
    uri::{filter_section::FilterSection, insertion::Insertion},
};
use cassiopeia_uri_template::uri_text::UriText;

/// One part of a composite URI template, in the order it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UriPart {
    /// Literal text, kept verbatim.
    Literal(UriText),
    /// One expression, whose value is inserted as `insertion` says; an expression that renders
    /// nothing makes the whole URI absent.
    Expression {
        /// The expression as a template of its own, written without the `| safe` a raw insertion
        /// carries.
        template: TemplateSource,
        /// How its value is inserted.
        insertion: Insertion,
    },
    /// A filter section, whose filtered text is inserted as it is; one whose text is absent, or
    /// filters to nothing, makes the whole URI absent.
    Section(FilterSection),
}
