//! The `id` of an entity template, read on its own, as a tool writing a mapping checks one before
//! the document around it exists.

use crate::{
    reader::EntityItems,
    template_text::{TemplateRole, classified, template_names},
};
use cassiopeia_mapping::{
    refusal::refusal_reason::RefusalReason,
    template::{TemplateSource, uri::uri_template::UriTemplate},
};

/// The URI template `text` is as the `id` of an entity template that declares no `each`, read
/// exactly as a mapping format v5 document reads that `id`.
///
/// # Errors
/// Returns the [`RefusalReason`] reading the `id` in a document gives: a reserved name, `item`,
/// which no item is given for, `ids`, which no identifier is known for yet, or text that can never
/// render a URI.
pub fn read_entity_id(text: &str) -> Result<UriTemplate, RefusalReason> {
    template_names(text, TemplateRole::Id, EntityItems::None, &[])?;
    classified(&TemplateSource::new(text))
}

#[cfg(test)]
mod tests {
    use crate::entity_id::read_entity_id;
    use cassiopeia_mapping::{
        refusal::refusal_reason::RefusalReason,
        template::uri::{uri_template::UriForm, uri_template_error::UriTemplateError},
    };

    #[test]
    fn an_id_of_literal_text_around_an_expression_is_a_composite() {
        let id = read_entity_id("urn:ngsi-ld:WeatherObserved:{{ id }}").unwrap();

        assert!(matches!(id.form(), UriForm::Composite(_)));
    }

    #[test]
    fn literal_text_that_is_no_uri_text_can_never_render_a_uri() {
        assert!(matches!(
            read_entity_id("urn:ngsi-ld:Weather Observed:{{ id }}"),
            Err(RefusalReason::Uri(UriTemplateError::LiteralText { .. }))
        ));
    }

    #[test]
    fn a_literal_that_is_no_uri_can_never_render_one() {
        assert!(matches!(
            read_entity_id("not a uri"),
            Err(RefusalReason::Uri(UriTemplateError::LiteralNotUri { .. }))
        ));
    }

    #[test]
    fn an_id_reading_ids_is_refused_since_no_identifier_is_known_yet() {
        assert!(matches!(
            read_entity_id("urn:ngsi-ld:T:{{ ids.x }}"),
            Err(RefusalReason::IdsBeforeIdentifiers { .. })
        ));
    }

    #[test]
    fn an_id_reading_item_is_refused_without_each() {
        assert!(matches!(read_entity_id("urn:ngsi-ld:T:{{ item }}"), Err(RefusalReason::ItemOutsideEach)));
    }

    #[test]
    fn an_id_reading_a_reserved_name_is_refused() {
        assert!(matches!(
            read_entity_id("urn:ngsi-ld:T:{{ let }}"),
            Err(RefusalReason::ReservedTemplateName { name: "let" })
        ));
    }
}
