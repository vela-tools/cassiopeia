use crate::record_reference::RecordPath;
use cassiopeia_mapping::template::TemplateSource;
use cassiopeia_ngsi_ld::entity::type_name::TypeName;
use cassiopeia_ngsi_v2::{entity::builtin_attribute::BuiltinAttribute, record_member::ENTITY_MEMBER};

/// The prefix of the URN namespace NGSI-LD recommends for an entity's id, compared as written, in
/// lowercase (ETSI GS CIM 009 v1.9.1 annex A.3).
pub(crate) const NGSI_LD_PREFIX: &str = "urn:ngsi-ld:";

/// The template of an entity's `id` for an entity of the NGSI-LD type `entity_type`.
///
/// An id in the namespace is kept as it is, and any other is wrapped as
/// `urn:ngsi-ld:<type>:<id>`, encoded as a URI template encodes a value. The template tests each id,
/// whatever ids were observed: an id of the other kind read later would otherwise be wrapped a second
/// time into a valid URN, and nothing would report it.
#[must_use]
pub fn entity_id(entity_type: &TypeName) -> TemplateSource {
    TemplateSource::new(tested_id(&RecordPath::entity_id(), entity_type))
}

/// The template of the `object` of a Relationship to an entity of the NGSI-LD type `target`, whose
/// value the record expression `value` reads: the template that tests an id, inside a guard for a
/// record without the attribute or without a value.
#[must_use]
pub fn object(value: &RecordPath, target: &TypeName) -> TemplateSource {
    TemplateSource::new(format!("{{% if {value} %}}{}{{% endif %}}", tested_id(value, target)))
}

/// The id form that includes the last level of the entity's service path, which tells apart two
/// entities of one id in two paths.
#[must_use]
pub fn id_with_service_path(entity_type: &TypeName) -> TemplateSource {
    let path = BuiltinAttribute::ServicePath.name();
    TemplateSource::new(format!(
        "{NGSI_LD_PREFIX}{entity_type}:{{{{ {ENTITY_MEMBER}.{path} | split(pat='/') | last }}}}:{{{{ {} }}}}",
        RecordPath::entity_id()
    ))
}

/// The template text that keeps the id `expression` reads when it is in the namespace, and else
/// wraps it as an id of `entity_type`.
fn tested_id(expression: &RecordPath, entity_type: &TypeName) -> String {
    format!(
        "{{% if {expression} is starting_with(pat='{NGSI_LD_PREFIX}') %}}{{{{ {expression} | safe }}}}{{% else %}}{NGSI_LD_PREFIX}{entity_type}:{{{{ {expression} }}}}{{% endif %}}"
    )
}

#[cfg(test)]
mod tests {
    use crate::{
        identifier_shape::{entity_id, id_with_service_path, object},
        record_reference::{ReadMember, RecordReference},
        test_cases::{ids_in_the_namespace, ids_of_both_kinds, ids_outside_the_namespace},
    };
    use cassiopeia_ngsi_ld::entity::type_name::TypeName;
    use cassiopeia_ngsi_v2::attribute_name::AttributeName;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn an_id_is_kept_in_the_namespace_and_wrapped_outside_it() {
        assert_eq!(
            entity_id(&TypeName::new("AirQualityObserved").unwrap()).as_str(),
            "{% if entity.id is starting_with(pat='urn:ngsi-ld:') %}{{ entity.id | safe }}{% else %}urn:ngsi-ld:AirQualityObserved:{{ entity.id }}{% endif %}"
        );
    }

    #[test]
    fn an_object_is_the_tested_id_behind_a_guard() {
        let value = RecordReference::attribute(&AttributeName::from("refDevice".to_owned()))
            .unwrap()
            .expression(ReadMember::Value);

        assert_eq!(
            object(&value, &TypeName::new("Device").unwrap()).as_str(),
            "{% if attributes.refDevice.value %}{% if attributes.refDevice.value is starting_with(pat='urn:ngsi-ld:') %}{{ attributes.refDevice.value | safe }}{% else %}urn:ngsi-ld:Device:{{ attributes.refDevice.value }}{% endif %}{% endif %}"
        );
    }

    #[test]
    fn the_id_form_with_the_service_path_holds_its_last_level() {
        assert_eq!(
            id_with_service_path(&TypeName::new("Device").unwrap()).as_str(),
            "urn:ngsi-ld:Device:{{ entity.servicePath | split(pat='/') | last }}:{{ entity.id }}"
        );
    }

    #[test]
    fn every_id_gets_the_template_that_tests_it() {
        for case in [ids_in_the_namespace(), ids_outside_the_namespace(), ids_of_both_kinds()] {
            let scaffolded = case.scaffolded();

            assert_eq!(
                scaffolded.member("id"),
                Some(&json!(
                    "{% if entity.id is starting_with(pat='urn:ngsi-ld:') %}{{ entity.id | safe }}{% else %}urn:ngsi-ld:Device:{{ entity.id }}{% endif %}"
                ))
            );
            assert_eq!(scaffolded.notes(), Vec::<String>::new());
        }
    }
}
