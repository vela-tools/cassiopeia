use crate::print_error::{PrintError, UnprintableConstruct};
use cassiopeia_mapping::{
    refusal::declaration_path::DeclarationPath,
    template::{
        TemplateSource,
        template_namespaces::TemplateNamespaces,
        uri::uri_template::{UriForm, UriTemplate},
    },
};

/// The text the URI template at `path` is written as, which reading it classifies back into the
/// template.
///
/// # Errors
/// Returns [`PrintError`] for a template reading the namespaces of mapping format v4, and for one
/// whose text classifies as another form, which no reading of v5 text gives.
pub(crate) fn uri_text(path: &DeclarationPath, template: &UriTemplate) -> Result<String, PrintError> {
    if template.namespaces() != TemplateNamespaces::Entities {
        return Err(PrintError::new(path.clone(), UnprintableConstruct::V4Namespaces));
    }
    let text = template.form().to_string();
    match UriForm::classify(&TemplateSource::new(text.as_str())) {
        Ok(form) if &form == template.form() => Ok(text),
        Ok(_) | Err(_) => Err(PrintError::new(path.clone(), UnprintableConstruct::UriForm)),
    }
}
