use crate::template::{TemplateSource, binding_reads::BindingReads, template_namespaces::TemplateNamespaces, uri::uri_part::UriPart};
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
use getset::{CopyGetters, Getters};
use std::fmt;
use vec1::Vec1;

/// A member whose value is a URI, written as a template: an entity's identifier or a
/// Relationship's object.
///
/// What the mapping writes is the identifier: a value inserted into literal text is encoded, so it
/// can never change the structure of the URI (RFC 6570's `{var}`). The template's own namespaces are
/// fixed with it, since one written by an author and one Cassiopeia writes to link two entities may
/// read different names.
#[derive(Debug, Clone, PartialEq, Eq, CopyGetters, Getters)]
pub struct UriTemplate {
    /// The form the template takes.
    #[getset(get = "pub")]
    form: UriForm,
    /// The namespaces the template reads.
    #[getset(get_copy = "pub")]
    namespaces: TemplateNamespaces,
}

impl UriTemplate {
    /// The template of `form`, reading `namespaces`.
    #[must_use]
    pub const fn new(form: UriForm, namespaces: TemplateNamespaces) -> UriTemplate {
        UriTemplate { form, namespaces }
    }

    /// What the template reads of `ids` and `item`: nothing, unless its namespaces read them.
    #[must_use]
    pub fn binding_reads(&self) -> BindingReads {
        let mut reads = BindingReads::nothing();
        if !self.namespaces.reads_entities() {
            return reads;
        }
        match &self.form {
            UriForm::Literal(_) => {}
            UriForm::Whole(source) | UriForm::Rendered(source) => reads.absorb(BindingReads::of_source(source.as_str())),
            UriForm::Composite(parts) => {
                for part in parts {
                    match part {
                        UriPart::Literal(_) => {}
                        UriPart::Expression { template, .. } => reads.absorb(BindingReads::of_source(template.as_str())),
                        UriPart::Section(section) => {
                            for template in section.body() {
                                reads.absorb(BindingReads::of_source(template.as_str()));
                            }
                        }
                    }
                }
            }
        }
        reads
    }
}

/// The form a URI template takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UriForm {
    /// Text with no template syntax, naming one URI for every record.
    Literal(NgsiLdUri),
    /// A template whose whole output is one expression, with nothing around it: its value is the
    /// URI, used as written. In a list position, an array gives one URI per item. A missing, null
    /// or empty value gives no URI.
    Whole(TemplateSource),
    /// Literal text with expressions and filter sections, assembled part by part; any part that
    /// renders nothing makes the whole URI absent.
    Composite(Vec1<UriPart>),
    /// Any other template, rendered whole by the engine with the encoding rule as the escape of every
    /// expression; output that is empty gives no URI.
    Rendered(TemplateSource),
}

// Manual because a form is written as the text its classification reads back, part by part, which
// no derive assembles: `classify` of a form's text is the form, for every form `classify` gives.
impl fmt::Display for UriForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UriForm::Literal(uri) => formatter.write_str(uri.as_str()),
            UriForm::Whole(source) | UriForm::Rendered(source) => formatter.write_str(source.as_str()),
            UriForm::Composite(parts) => parts.iter().try_for_each(|part| write!(formatter, "{part}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::template::{TemplateSource, uri::uri_template::UriForm};
    use pretty_assertions::assert_eq;

    #[test]
    fn every_form_is_written_as_the_text_its_classification_reads_back() {
        for text in [
            "urn:ngsi-ld:Device:gateway",
            "{{ uri }}",
            "urn:ngsi-ld:T:{{ x | ascii_id }}",
            "urn:ngsi-ld:T:{{ x }}-{{ y | safe }}",
            "urn:ngsi-ld:T:{{x}}-{{y | safe}}",
            "urn:ngsi-ld:T:{% filter ascii_id %}Station-{{ x | safe }}{% endfilter %}",
            "urn:ngsi-ld:T:{% filter ascii_id %}{% if a %}{{ a | safe }}{% else %}{{ b | lower | safe }}{% endif %}{% endfilter %}",
            "{{ ids.owner }}",
            "{% if true %}urn:ngsi-ld:T:{{ x }}{% endif %}",
        ] {
            let form = UriForm::classify(&TemplateSource::new(text)).unwrap();

            assert_eq!(form.to_string(), text, "{text}");
            assert_eq!(UriForm::classify(&TemplateSource::new(form.to_string())).unwrap(), form, "{text}");
        }
    }
}
