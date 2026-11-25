use crate::document::template_form::TemplateForm;
use cassiopeia_ngsi_ld::entity::attribute::vocab_term::VocabTerm;
use derive_where::derive_where;

/// One value of a `VocabProperty`'s `vocab` as a mapping declares it (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.20.2).
#[derive_where(Debug, Clone, PartialEq)]
pub enum VocabTemplate<F: TemplateForm> {
    /// Text with no template syntax, checked when the mapping is loaded.
    Literal(VocabTerm),
    /// A URI template, whose rendered text is checked as a vocabulary value rather than as a URI.
    Template(F::Uri),
}
