use crate::refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason};
use derive_more::Display;
use std::{error::Error, path::PathBuf};

/// A mapping format v5 document refused when it loads: the declaration that cannot load, and why.
#[derive(Debug, Display)]
#[display("The mapping document at '{}' cannot load: {declaration} {reason}", document.display())]
pub struct DocumentRefusal {
    /// The mapping document.
    pub document: PathBuf,
    /// The declaration that cannot load.
    pub declaration: DeclarationPath,
    /// Why it cannot.
    pub reason: RefusalReason,
}

// Manual because the reason is already the end of the message, so the refusal's cause is the
// reason's own cause, such as why a label breaks the grammar, which no derive forwards past a field
// the message prints.
impl Error for DocumentRefusal {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.reason.source()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        document::entity_label::EntityLabel,
        refusal::{declaration_path::DeclarationPath, document_refusal::DocumentRefusal, refusal_reason::RefusalReason},
    };
    use cassiopeia_ngsi_ld::entity::name::NameBuf;
    use std::{error::Error, path::PathBuf};

    #[test]
    fn a_refusal_names_the_document_and_declaration_and_carries_the_cause_of_its_reason() {
        let cause = NameBuf::new("a b").unwrap_err();
        let refusal = DocumentRefusal {
            document: PathBuf::from("m.json5"),
            declaration: DeclarationPath::document().label(&EntityLabel::new("s").unwrap()).key("a b"),
            reason: RefusalReason::InvalidName(cause),
        };

        assert!(
            refusal
                .to_string()
                .starts_with("The mapping document at 'm.json5' cannot load: `s.a b` is no NGSI-LD name")
        );
        assert_eq!(refusal.source().map(ToString::to_string), Some(NameBuf::new("a b").unwrap_err().to_string()));
    }

    #[test]
    fn a_reason_without_a_cause_gives_the_refusal_none() {
        let refusal = DocumentRefusal {
            document: PathBuf::from("m.json5"),
            declaration: DeclarationPath::document(),
            reason: RefusalReason::NoEntityTemplate,
        };

        assert!(refusal.source().is_none());
    }
}
