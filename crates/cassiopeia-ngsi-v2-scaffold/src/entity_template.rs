use crate::{
    attribute_reading::RuleContext,
    declaration_building::uri,
    entity_attributes::attribute_declarations,
    error::ScaffoldError,
    identifier_shape::{entity_id, id_with_service_path},
    observed_type::ObservedType,
    scaffold_note::ScaffoldNote,
};
use cassiopeia_mapping::{
    document::{entity_template::EntityTemplate, scope_declaration::ScopeDeclaration},
    template::TemplateSource,
};
use cassiopeia_ngsi_ld::entity::{entity_types::EntityTypes, type_name::TypeName};
use cassiopeia_ngsi_v2::{
    entity::{builtin_attribute::BuiltinAttribute, entity_service_path::EntityServicePath},
    record_member::ENTITY_MEMBER,
};
use lazy_regex::{Regex, regex};
use vec1::{Vec1, vec1};

/// The entity template of the type `observed` describes, whose entities are of the NGSI-LD type
/// `entity_type`, every note on the way added to `notes`: those on its ids and service paths, then
/// those on each attribute.
///
/// The `id` is the template that tests each id, the `scope` the template that gives the service path
/// where it is a legal scope, and `expiresAt` the builtin `dateExpires` when an entity had one.
///
/// # Errors
/// Returns [`ScaffoldError::Name`] for a name the rules make no NGSI-LD name, and
/// [`ScaffoldError::UriTemplate`] for a template that can never render a URI, neither of which the
/// rules give.
pub fn entity_template(
    context: RuleContext<'_>,
    observed: &ObservedType,
    entity_type: &TypeName,
    notes: &mut Vec<ScaffoldNote>,
) -> Result<EntityTemplate, ScaffoldError> {
    note_ids(context, observed, entity_type, notes);
    notes.extend(
        observed
            .service_paths()
            .iter()
            .filter(|path| !gives_scope(path))
            .map(|path| ScaffoldNote::NoScope {
                entity_type: context.entity_type.clone(),
                // The note names the path apart from what was observed.
                path: path.clone(),
            }),
    );
    let expires = BuiltinAttribute::DateExpires.name();
    Ok(EntityTemplate::builder()
        .id(uri(context.entity_type, entity_id(entity_type))?)
        // The template names its type apart from the naming of every known type.
        .entity_type(EntityTypes::from(Vec1::new(entity_type.clone())))
        .scope(Some(ScopeDeclaration::new(vec1![TemplateSource::new(scope())])))
        .expires_at(observed.expires().then(|| TemplateSource::new(format!("{{{{ {ENTITY_MEMBER}.{expires} }}}}"))))
        .attributes(attribute_declarations(context, observed, notes)?)
        .build())
}

/// The template of an entity's `scope`: the service path where every level starts with a letter,
/// which is a legal scope (ETSI GS CIM 009 v1.9.1 clause 4.18), and nothing otherwise, so an entity
/// in `/`, or in a path a level of which starts with a digit, is still written.
fn scope() -> String {
    let path = format!("{ENTITY_MEMBER}.{}", BuiltinAttribute::ServicePath.name());
    format!(
        "{{% if {path} and {path} is matching(pat='{}') %}}{{{{ {path} }}}}{{% endif %}}",
        scope_pattern().as_str()
    )
}

/// What a service path that gives a scope matches. A service path level holds only ASCII letters,
/// digits and underscores, so ASCII is enough.
fn scope_pattern() -> &'static Regex {
    regex!(r"^(/[A-Za-z][A-Za-z0-9_]*)+$")
}

/// Whether the service path `path` gives a scope.
fn gives_scope(path: &EntityServicePath) -> bool {
    scope_pattern().is_match(path.as_str())
}

/// Adds the note on the ids of the type `observed` describes that were seen in more than one service
/// path: their records merge into one entity, since the id is built from the type and the NGSI-v2 id
/// alone. One note names the first such id and counts the others.
fn note_ids(context: RuleContext<'_>, observed: &ObservedType, entity_type: &TypeName, notes: &mut Vec<ScaffoldNote>) {
    let mut several = observed.ids().iter().filter(|(_, paths)| paths.len() > 1);
    if let Some((id, paths)) = several.next() {
        notes.push(ScaffoldNote::IdInSeveralPaths {
            entity_type: context.entity_type.clone(),
            // The note names the id and its paths apart from what was observed.
            id: id.clone(),
            paths: paths.iter().cloned().collect(),
            more: several.count(),
            id_form: TemplateSource::new(id_with_service_path(entity_type)),
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        test_case::{Case, attribute, entity},
        test_cases::{expiring_entity, legal_names, one_id_in_two_paths, paths_without_scope},
    };
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn one_id_in_several_service_paths_is_reported() {
        let one_path = Case::new("Device", [entity("Device", "d-1", json!({"servicePath": attribute("Text", json!("/A"))}))]).scaffolded();

        let two_paths = one_id_in_two_paths().scaffolded();

        assert_eq!(two_paths.template, one_path.template);
        assert_eq!(
            two_paths.notes(),
            [
                "`Device`: the id `d-1` is in `/A` and `/B`; their records merge into one entity, unless the id holds the service path: `urn:ngsi-ld:Device:{{ entity.servicePath | split(pat='/') | last }}:{{ entity.id }}`"
            ]
        );
    }

    #[test]
    fn date_expires_is_the_entitys_expiry() {
        assert_eq!(expiring_entity().scaffolded().member("expiresAt"), Some(&json!("{{ entity.dateExpires }}")));
        assert_eq!(legal_names().scaffolded().member("expiresAt"), None);
    }

    #[test]
    fn the_scope_is_always_guarded() {
        for case in [legal_names(), expiring_entity(), paths_without_scope()] {
            assert_eq!(
                case.scaffolded().member("scope"),
                Some(&json!(
                    "{% if entity.servicePath and entity.servicePath is matching(pat='^(/[A-Za-z][A-Za-z0-9_]*)+$') %}{{ entity.servicePath }}{% endif %}"
                ))
            );
        }
    }

    #[test]
    fn paths_that_give_no_scope_are_reported() {
        assert_eq!(
            paths_without_scope().scaffolded().notes(),
            [
                "`Station`: the service path `/` gives no scope",
                "`Station`: the service path `/2026/Stations` gives no scope"
            ]
        );
    }
}
