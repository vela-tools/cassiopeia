use crate::template::{
    TemplateSource,
    source_rewrite::with_safe_expressions,
    uri::{filter_section::FilterSection, insertion::Insertion},
};
use cassiopeia_uri_template::uri_text::UriText;
use std::fmt;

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

// Manual because a raw expression is written back with the `| safe` its template is held without,
// which no derive writes.
impl fmt::Display for UriPart {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UriPart::Literal(literal) => formatter.write_str(literal.as_str()),
            UriPart::Expression {
                template,
                insertion: Insertion::Encoded,
            } => formatter.write_str(template.as_str()),
            UriPart::Expression {
                template,
                insertion: Insertion::Raw,
            } => formatter.write_str(with_safe_expressions(template).as_str()),
            UriPart::Section(section) => write!(formatter, "{section}"),
        }
    }
}
